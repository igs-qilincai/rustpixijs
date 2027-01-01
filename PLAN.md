# rpixi：以 Rust 重寫 PixiJS 的實作計畫

狀態：v27，已通過子代理複核（2027-01-02）
基準版本：PixiJS 8.24.0（tag `v8.24.0`，MIT）
工具鏈：Rust 1.101.0，targets `aarch64-apple-darwin`、`wasm32-unknown-unknown`
鎖定版本：wgpu 31.0.1、winit 0.30.13（不用 0.31 beta）、accesskit_winit 0.34.3、cosmic-text 0.19.0。earcut 不用 crate，見「向量圖形」一項

## 1. 目標與範圍

使用者已決定：
- 路線 A：Rust 原生 2D 引擎，沿用 Pixi v8 的架構與 API 語意，不做 JS drop-in 相容。
- 桌面與 Web 並重，兩者都是每個里程碑的驗收平台。
- 用途：純技術測試。原始碼放在公開的 GitHub repo；不上 crates.io，所有 crate 維持 `publish = false`。README 寫明：自行撰寫的部分保留所有權利，尚未授權他人使用；移植自第三方的部分依其原授權；`rpixi-spine` 另依 Spine Runtimes License。
- 最後要與 PixiJS 做性能比較，見第 8 節。
- 官網全部 demo 都要實作、驗證並比較性能，見第 4.2 節。
- Spine 要做；GIF、HTMLText、DOM 疊層、accessibility 也納入範圍，排在核心之後。

各平台定義：

| 功能 | Web | 桌面 | 完成條件 |
|---|---|---|---|
| GIF | 解碼為影格貼圖並播放 | 同左，同一份實作 | 影格數、延遲、disposal 與測試檔相符 |
| HTMLText | 有限標籤的 rich text，自有排版器；支援 b、strong、i、em、u、s、span（color、font-size、font-family、font-weight）、br、p | 同左，同一份實作 | 每個標籤有自建基準圖 |
| DOM 疊層 | 節點與 DOM 元素同步位置 | 不提供；以 `cfg(target_arch = "wasm32")` 隔離 | Chrome 中元素位置與節點 bounds 誤差 ≤ 1 px |
| accessibility | 隱藏的 DOM 鏡像層 | AccessKit | 樹狀結構的角色、名稱、焦點順序有自動測試 |
| VideoSource | HTMLVideoElement | 只提供逐幀上傳 API，不內建解碼器 | Web 跳到已知時間後，擷取的顏色符合該影格；桌面逐幀上傳後內容正確 |

其他上游功能：

| 功能 | 決定 |
|---|---|
| prepare、GC 系統、math-extras、Graphics 匯出 SVG | 做，排入 M6 |
| OffscreenCanvas | 支援在主執行緒使用；Web Worker 先不做，設計上不得假設一定有 `window` |
| html-source | 上游標示為實驗性且依賴瀏覽器專屬 API，引擎不提供；對應的 demo 依第 4.2 節處理 |
| WebGL1、Canvas 2D renderer | 不做，wgpu 沒有這兩種後端 |
| 既有 Pixi JS 程式碼相容層 | 不做 |

## 2. 上游規模

- `src/` 754 個 TS 檔；去註解與空行後約 6.6–7.3 萬行（兩次估算）。
- 視覺測試 486 個場景；基準圖 webgpu 484、webgl2 475。
- 上游比對方式：預設 128×128、pixelmatch threshold 0.2、差異 ≤ 100 px，部分場景自訂。基準圖在 macOS 上以 Electron 32.1.2 產生。
- text、text-html、text-split 共 183 個場景依賴瀏覽器字型光柵化，不逐像素比對。其餘 303 個列入 `scenes.toml`。

## 3. 架構

```
crates/rpixi-core     數學、顏色、場景圖、bounds、InstructionSet、圖形路徑與三角化、hit test；不依賴 GPU 與視窗
crates/rpixi-render   wgpu 後端：RenderGroup 執行、batcher、貼圖、mask、filter、離屏擷取
crates/rpixi-text     字型、排版、glyph 光柵化、BitmapFont 解析、SDF
crates/rpixi-spine    Spine 整合（可選，獨立授權）
crates/rpixi          facade：Application、ticker、資源、事件、winit/web 整合
tests/visual          離屏渲染與瀏覽器執行器，與基準圖比對；scenes.toml
examples/             桌面與 Web 共用範例
```

設計決定：
1. **場景圖**：`slotmap` arena 加 `NodeId`。不使用 `Rc<RefCell>`。
2. **節點與 crate 邊界**：
   - core 定義 `trait View`，不要求 `Send`（Web 上的自訂 view 可能持有 JS 物件）；事件 handler、`onRender` 與共用資源表也不要求。每幀順序固定，屬於凍結介面：
     1. `onRender`。在此階段才首次掛上回呼的節點，從下一幀開始執行。

        1a. 整理共用資源：每個共用資源執行一次 `maintain`。只有此時可以搬移或移除內容（例如整理 atlas），並更新版本號。

        1b. 收集變更：依共用資源版本、變更通知與貼圖尺寸標記受影響的 view。此後到本幀結束，共用資源的版本號不得再變；若改變則回報錯誤，下一幀補做。
     2. `prepare(&mut self, ctx)`：對有變更的 view 排版或算姿勢、刷新 bounds，並可設定子節點的區域變換、alpha 與可見性。先父後子；此時讀到的世界變換由 core 沿父節點即時計算，不是上一幀的值。可重複呼叫，不推進時間。
     3. core 計算變換、繼承的 alpha 與混色。
     4. `validate(&mut self, ctx)`：回報結構是否改變，算出的頂點可供後續沿用。
     5. 同一 RenderGroup 中任一 view 的結構改變，就整組重新 `emit`；否則只對有變更的 view 呼叫 `update`。
   - `bounds(&self)` 與 `contains_point(&self)` 只讀快取，查詢前由 core 先對其祖先、該節點與子樹中有變更者執行 `prepare`。
   - `ctx` 提供當下的世界變換、解析度、統計計數，以及以型別為鍵的共用資源表；字型庫與 atlas 由下游 crate 定義，core 不認得其型別。第 3 步之後另提供繼承的 alpha 與混色。共用資源帶版本號，改變時使用它的 view 標記為變更。
   - 元素與 GPU 無關：頂點、`u32` 索引、`TextureId`、`BlendMode`、材質 id，使用節點區域座標；變換、tint、alpha、roundPixels 由 render 套用。view 為每個元素指定鍵，`update` 以鍵更新頂點、UV、顏色與貼圖。元素數、頂點數、索引、混色或材質改變即為結構改變。
   - 批次切分只存在 render。換貼圖不算結構改變；放不進原批次時由 render 重切批次，不重建指令。
   - `emit` 可插入指定子節點的子樹、輸出由 render 端登記的 pipe 執行的自訂指令，也可成對開始與結束「多邊形遮罩」或「獨立合成」區段。獨立合成區段內不可插入子節點，違反時略過該子節點並回報錯誤；段內元素不套用節點的 alpha，由整段合成時套用一次。
   - 節點離開場景或刪除時通知 view，以釋放共用資源中的資料。
   - `NodeKind` 只含 core 自有型別；text、spine 等下游節點一律走 `Custom(Box<dyn View>)`。
   - InstructionSet 是 core 的純資料。GPU 資源與 cacheAsTexture 的貼圖放在 render，以 RenderGroup id 索引。快取貼圖只在使用者要求更新、選項或解析度改變、尚無貼圖或裝置重建時重畫，內容改變不自動更新，與上游相同。
   - `onRender` 取得 `&mut Scene` 與不含 wgpu 型別的 context，內含 delta time。
   - `Custom` 節點可取回具體型別並標記變更。
3. **保留式渲染**：保留 v8 的 RenderGroup、InstructionSet、dirty flag。結構未變時不得重建指令，要有測試證明。RenderLayer 影響 renderable 收集的走訪，與核心一起設計。
4. **GPU**：wgpu 31。桌面用 Metal／Vulkan／DX12。Web 開啟 `webgpu` 與 `webgl` feature，依序嘗試 WebGPU、WebGL2，直到成功建立 device，不用 `new_instance_with_webgpu_detection`（它只檢查 adapter，device 建立失敗時不會退回）。WebGPU 先取得 device 才碰 canvas；WebGL2 必須先建立 surface 才找得到 adapter。device 建好後的步驟若失敗，先 destroy 再退回。rpixi 對 `webglcontextlost` 呼叫 `preventDefault()`，等 `webglcontextrestored` 後才在同一 canvas 重開，或換新的 canvas；提早重開要回傳錯誤，不得 panic。MSAA 目標若可能以不清除的方式重開（filter 或 mask 彈回、`clear: false`），顏色樣本與 depth／stencil 都要保留，不得只用 resolve 後的貼圖還原；確定不會重開時可以丟棄，例如視窗目標當幀的最後一個 pass，或使用者標明只用一次的目標。canvas 一旦取得 context 就不能換類型，重建時若要更換後端，必須換新的 canvas；WebGPU surface 建立後才失敗而退回時也一樣。limits 用 `downlevel_webgl2_defaults().using_resolution(...)`，`max_buffer_size` 依 adapter 提高。每個 device 都要裝錯誤處理，緩衝不用 `mapped_at_creation`。wgpu 型別不得出現在 core 的 API。
5. **Shader**：只寫 WGSL，須在 WebGL2 限制內可用：每批最多 16 張貼圖、每張貼圖只搭配一個 sampler、無 storage buffer、無 compute。Chrome WebGPU 不會強制套用較低的 limits，所以是否符合只能由 Metal 或 WebGL2 的測試證明。
6. **Batcher**：頂點格式必須可自訂。graphics-smooth 與 Spine 雙色染色都需要額外屬性。
7. **向量圖形**：移植 Pixi 自己的路徑建構、線條與 fill 演算法。三角化移植 PixiJS 鎖定的 earcut 3.0.2（ISC），不用 `earcut` crate：索引要與上游完全相同，並以步數計數器限制整張圖的工作量，點數或洞數本身不構成略過的理由。PixiJS 幾秒內畫得出的圖不得略過；上游會無限迴圈或超過步數上限的多邊形，略過並警告。PixiJS 升級 earcut 時才跟著更新，並重跑索引比對。不用 lyon。漸層貼圖自行產生，上游是用 Canvas 2D。
8. **文字**：`cosmic-text` 只負責單行塑形與 bidi；斷行、字距、對齊、行高依 Pixi 規則自行實作。預設換行模式與 Pixi 相同，另提供適合中文的 Unicode 模式，中文範例使用後者。自建 glyph atlas，使用中的項目不移動或以版本號通知；繼承 alpha 小於 1 或非 normal 混色，且有描邊、陰影或字形重疊時，改用整塊合成的貼圖；漸層、pattern、模糊陰影與套用 filter 的文字也是。字型一律由資源載入，不內嵌進 WASM。WOFF 與 WOFF2 由資源載入層先解碼成 TTF／OTF 再交給文字庫，使用純 Rust 的 `wuff`（MIT），以 Cargo feature `woff` 控制，預設開啟；WASM 增加的體積由 W2 (d) 實測並記錄。字型家族名稱比對不分大小寫，與 CSS 相同（只限向量字型，BitmapFont 名稱照上游區分）。BitmapText 與完整文字以 Cargo feature 分開。測試使用固定字型檔。
9. **事件**：沿用捕獲／目標／冒泡語意。handler 以 id 登記，簽名為 `FnMut(&mut Context<'_>, &mut FederatedEvent)`，呼叫期間取出再放回；ticker callback 取得同樣的 context。context 提供 `&mut Scene`、畫面尺寸、ticker 啟停，以及：
   - 同步 render：對指定節點執行一次完整的 `Scene::update`（`delta_ms` 為 0，解析度取目標貼圖的），再呼叫 `Renderer::render`。與上游相同，該節點會成為 RenderGroup，子樹的 `onRender` 也會執行。報告中的錯誤、計數與 `needs_frame` 併入下一個畫面幀。畫面幀一律重新 `update` 主根後才繪製。
   - 非同步工作（擷取、資源載入）：由應用層持有並推進，完成時以新的 context 回呼，等待期間照常更新與繪製。

   事件與 ticker 只在 `Scene::update` 之外執行，`onRender` 不提供 render，在其中呼叫 `Scene::update` 會回報錯誤。W2.5 修正 `EventHandler` 與 `notify_listeners`，並建立含 scene 與 render 的 context；其餘方法由 W3 (d) 加入，不再改簽名。呼叫後若節點已刪除就丟棄；若已被換掉就保留新的；派發途中的新增與移除不得遺失。
10. **Spine**：見第 7 節。
11. **錯誤處理**：library 不因使用者輸入而 panic，回傳 `Result`。

## 4. 里程碑

共同完成條件：
- `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全部通過；可在 Web 使用的 crate 都能以 `wasm32-unknown-unknown` 建置。
- W1 (b) 產出 `tests/visual/scenes.toml`。303 個場景各標：里程碑（以最晚需要的功能為準）、適用後端、基準來源（`upstream`、`self`、`excluded`），後兩者要附理由；`upstream` 若縮小適用後端，除了上游沒有基準圖以外也要附理由。不得有未標記者。各里程碑只驗收標給自己的場景。
  - `upstream`：在適用後端執行並比對。Metal 離屏與 Chrome WebGPU 對 `-webgpu.png`，Chrome WebGL2 對 `-webgl2.png`；上游沒有該後端基準圖者不列入該後端。上游某後端的基準圖有誤時，可逐後端改指定另一張並附理由。除了上游的 pixelmatch 門檻，另加嚴格守門：預設每通道容差 4，超出的像素數不得高於該場景的門檻；例外逐筆附理由。門檻以真正的 PixiJS 輸出校準，不只用兩張上游圖互比；只能依 PixiJS 的輸出調整，不能依 rpixi 的輸出。
  - `self`：依賴瀏覽器字型的場景。使用固定字型的自建基準圖，三個後端都要跑；首次建立的基準圖由複核者看圖確認。
  - `excluded`：只限需要 compute 或 storage 的場景，只測 Pixi 內部快取、在 rpixi 沒有對應物的場景，依賴瀏覽器或原生 API、在該後端沒有對應物的場景，以及只測 rpixi 不公開的底層編碼 API 的場景。名單由主 session 核可。
- 重量一次 WASM 體積並記錄；含 WebGL2 的版本 gzip 後超過 3 MB 時停下來回報。
- 不得放寬門檻來過關。未通過的場景逐一列出原因與證據，由主 session 決定是否接受。

| 階段 | 內容 | 額外完成條件 |
|---|---|---|
| M0 驗證 | workspace、sprite spike、比對工具、WASM 體積量測 | 三後端畫面一致；報告 WebGPU-only 與含 WebGL2 的 gzip 後體積，後者超過 3 MB 時停下來回報 |
| M1 核心 | 場景圖、變換、bounds、RenderGroup、InstructionSet、RenderLayer、batcher、貼圖、RenderTexture、`generateTexture`、最小圖片載入、基本混色、Sprite | 指令重用測試 |
| M2 Graphics | 路徑、fill、stroke、漸層、pattern、SVG path 與 SVG 文件解析、GraphicsContext、graphics-smooth | — |
| M3 特效 | scissor／stencil／alpha／color mask、filter 管線、內建 filter 與自訂 WGSL filter、進階混色、cacheAsTexture | — |
| M4 文字 | Text、BitmapText、由字型檔動態產生 BitmapFont、SplitText、SDF | 列出 text-bitmap 中使用預製字型、可比對上游的場景；其餘自建基準圖；中英文換行測試；繪製階段的 alpha 與陰影測試（4.2 節文字規則的最後一項） |
| M5 應用層 | Application、主執行緒的 OffscreenCanvas、ticker、事件、自訂游標圖片、資源載入、SVG 檔載入為貼圖（Web 照上游：以 data URI 交給 `Image`，畫到 2D canvas 後讀回，canvas 不設 `willReadFrequently`；桌面用 `resvg` 0.51.0，只在桌面編入，以 Cargo feature `svg` 控制，預設開啟，`<text>` 使用系統字型，與瀏覽器相同；沒有寬高時尺寸以鎖定的 Chrome 實測為準；`parseAsGraphicsContext` 由 Graphics 解析，照上游不套用 transform 與 viewBox）、spritesheet、AnimatedSprite、壓縮貼圖、擷取結果編碼為 PNG | 桌面與 Web 都能玩的小遊戲範例；事件語意測試 |
| M6 其餘物件 | Mesh、Rope、Plane、PerspectiveMesh、TilingSprite、NineSliceSprite、ParticleContainer、culling、自訂 Shader／UniformGroup／Geometry／State、MRT、3D／array／cube 貼圖、深度貼圖與複製、整數格式、flipY、畫進指定 mip 與 layer、prepare、GC、math-extras、SVG 匯出 | — |
| M7 收尾 | 效能調校（含先前延後的項目：`DrawPass` 略過重複設定，它可解參考到 wgpu 的 pass，外部直接使用後須清掉記錄；縮短 sprite 換貼圖的時間，目標沿用 W2-P 的 1.05 倍，未達時照實記錄；另試在主 pass 之前先畫完同一目標上各濾鏡的內容，減少主 pass 被打斷的次數；只用於不讀背景的濾鏡，並分批限制暫存貼圖，畫面不得改變；濾鏡或進階混色之後接著同一個 pass 畫，不重開；每幀改字的濾鏡文字直接畫進目標貼圖，少一次送出與一張暫存貼圖；描邊加模糊陰影的 CPU 時間；評估預設以 `+simd128` 編譯的速度、體積與瀏覽器支援；每幀新建的 `UniformGroup` 較快釋放）、API 文件、範例 | 調校前後的數據與改動說明；全部里程碑的場景、demo 與測試重跑通過 |
| M8 Spine | skeleton、atlas、動畫、skin、mesh attachment、clipping、混色、雙色染色、slot 物件（在指定 slot 插入節點）、動畫事件、hit test | 骨架姿勢與頂點對照官方 runtime 的輸出；桌面與 Web 播放正確 |
| M9 延伸 | GIF、HTMLText、DOM 疊層、accessibility、VideoSource | 第 1 節表格 |
| MD 官網 demo | 第 4.2 節 | 每個 demo 的每一格都有結論：`full` 與 `adapted` 全部通過，`n/a` 經使用者同意，`unsupported` 附證據 |
| M10 性能比較 | 依第 8 節執行，含全部官網 demo | `benchmarks/REPORT.md`、`benchmarks/DEMOS.md` 與原始數據齊全，並經獨立重測 |

比對工具自我測試：空白畫面不得通過。以下 7 個場景的基準圖與純背景差異不到 100 px，要加額外斷言：`alpha-tint`、`graphics-roundrect`、`skip-filter`、`alpha-mask-multiple-render-to-texture`、`invisible-stage-test`、`mask-out-of-viewport`、`root-container-visibility`。

### 4.1 場景以外的驗證

視覺場景都是靜態截圖，測不到互動、時間、資源生命週期與平台整合。上游另有 240 個單元測試檔、約 2,470 個案例，作為這些行為的規格。

- W1 (b) 另產出 `tests/upstream-tests.toml`：240 個測試檔各標負責的工作線、里程碑（W0 完成的標 `W0`）、處理方式（`port`、`partial`、`n/a`）與執行平台（`native`、`web`、`both`）。`partial` 要逐一列出不移植的案例與理由，`n/a` 要附理由。
- 測試由實作該模組的工作線在同一波移植，里程碑驗收線負責確認沒有遺漏。標為 `port` 的案例與 `partial` 中保留的案例須全數通過。複核者抽查理由，以及移植後的斷言是否與上游等價。
- 比照的是可觀察的行為，不是上游的內部結構。只驗證 mock 呼叫次數、私有欄位或快取鍵格式的案例可標為不移植。
- 事件、資源載入、剔除、prepare、GC 標 `both`。W1 (b) 的瀏覽器執行器除了場景，也要能執行這類測試並回報結果。
- 以數值比對半透明像素時，先把擷取值乘回 alpha 再比。

各檔的分類以 `tests/upstream-tests.toml` 為準。

下列功能另有專屬條件（括號內為上游案例的約略數量）：

| 功能 | 里程碑 | 除移植單元測試外的條件 |
|---|---|---|
| roundPixels（10） | M1 | 一張自建基準圖 |
| 進階混色（21 種） | M3 | 每種都測：固定的前景與背景色組（含半透明）下，GPU 輸出與 CPU 依上游 GLSL 的公式算出的值，每通道差 ≤ 2 |
| DisplacementFilter | M3 | 以已知位移圖驗證像素位移的方向與距離，並有自建基準圖 |
| Text、SplitText | M4 | 以上游 text 與 text-split 的 140 個場景為功能清單，每項功能至少一張自建基準圖；未涵蓋者逐一列出理由 |
| 事件與 hit test（56） | M5 | 桌面由 winit 事件轉換層注入，Web 由 Chrome 自動化送出真實指標事件。比對事件型別、target、currentTarget、階段、全域座標（誤差 ≤ 1 px）、button、buttons、detail；連續的 move 先合併；時間戳與 pointerId 不比對 |
| ticker（30） | M5 | 可注入時鐘；測試不依賴實際時間 |
| 資源與 spritesheet（149） | M5 | 桌面讀檔、Web 用 fetch，各測成功、來源不存在（桌面為檔案不存在，Web 為 404）與損壞檔；失敗回傳錯誤而不 panic。WOFF 與 WOFF2 依檔頭辨識，不看副檔名；每個檔案只解碼一次，再依各字重登記。`wuff` 0.2.10 對 WOFF 1 沒有輸出上限，所以呼叫前先檢查表格目錄：每張表的壓縮長度不大於原始長度，且範圍不超出檔案；全部原始長度（各補齊到 4 位元組）加檔頭與目錄不超過 128 MiB，與 `wuff` 對 WOFF2 的上限相同。不符即回報錯誤。測試含：原始長度造假、多張表指向同一段資料、截斷、隨機損壞、WOFF2 字型集合，桌面與 Chrome 都跑。測試直接呼叫解碼函式，不經背景執行緒，因為它會把 panic 轉成錯誤而掩蓋問題 |
| SVG 貼圖（桌面） | M5 | 不讀取外部檔案與網路，只接受內嵌的 data URI 圖片，內嵌圖片也受 `AssetLimits` 限制。在獨立的執行緒點陣化，不占用共用的載入執行緒；panic 轉成錯誤，超過 10 秒回報逾時。測試含外部引用、循環與大量展開的 `<use>`、深層巢狀、巢狀 mask。逾時的執行緒無法中止，記憶體也無法由外部限制，記入 `docs/DEVIATIONS.md` 為已知限制 |
| 壓縮貼圖（46） | M5 | 先列出支援表（容器 × 像素格式 × 後端）。有對應 GPU feature 的組合與基準圖比對，其餘測試回傳明確錯誤。KTX2 與 Basis 須自備測試檔 |
| Application 與 resize（15） | M5 | 桌面視窗與 Web 容器改變大小、resolution 為 1 與 2 時，畫布實際像素、投影與指標座標都正確 |
| 裝置或 context 遺失 | M5 | 回報遺失事件，並能以 CPU 端保留的來源資料重建 renderer 後畫出相同畫面。wgpu 不會回報 WebGL2 context 遺失，由 rpixi 自行偵測；遺失後擷取須回傳錯誤，不得無限等待 |
| AnimatedSprite（28） | M5 | 以固定時間步進比對影格序列，含循環、倒播與變速 |
| culling（22） | M6a | `cullable` 節點的 bounds 完全在視口外時，輸出元素數為 0（以 `RenderStats` 計）。未設 `cullArea` 的測試場景，剔除開與關的畫面相同 |
| prepare（14） | M6a | 預先上傳 TextureSource、Graphics、Text 後，第一次渲染的貼圖上傳、三角化與 glyph 光柵化次數皆為 0；批次頂點、索引與 uniform 寫入不計。AnimatedSprite 要排入全部影格（上游的對應分支走不到，不照搬） |
| GC（68） | M6a | 使用可注入時鐘。暖機 10 輪後記下存活資源數，再跑 990 輪並把時鐘推進超過閒置上限，執行 GC 後不得高於暖機值。每幀使用中的資源不得被回收；被回收者再次使用時自動重建且畫面相同 |
| math-extras（54） | M6a | 無額外條件 |
| SVG 匯出（19） | M6a | 測試輸入限純色與漸層的 fill、stroke，含挖空；匯出後讀回渲染，與原圖比對在共同門檻內。貼圖、pattern、stroke alignment、漸層色標透明度列為已知限制 |
| Spine | M8 | 見第 4 節表格與第 7 節 |
| GIF（21）、DOM 疊層（22）、accessibility（15） | M9 | 見第 1 節表格 |

### 4.2 官網 demo

使用者要求：官網全部 demo 都要做，逐一驗證並逐一比較性能。

範圍以 2026-12-31 的官網 8.x 範例頁與文件頁為準，共 115 個：
- PixiJS repo 8.24.0 的 `examples/`：103 個（MIT）。
- 同一 repo 嵌在文件頁的 4 個（MIT）：`src/__docs__/examples/` 的 `scene-graph-order`、`scene-graph-parent`，`src/scene/__docs__/examples/` 的 `pixelLine`、`smoothGraphics`。
- 官網 repo（pixijs/pixijs.com，commit 4379ea2f46ab764e4b0f4363317d714731b4ebb5）的 `blog/examples/`：8 個。該 repo 沒有授權聲明，只依畫面與行為重寫，不逐行移植。
- 官網隱藏的也納入。不含 3D 範例，那是另一個產品 `@pixi/3d`。

清單 `tests/demos.toml`：每個 demo 記錄所需功能與里程碑、第三方套件、素材與來源授權、截圖步數、輸入腳本、放大方式，並對 P-GPU、P-GL、R-GPU、R-GL、R-N 各記一格。
- PixiJS 的格子只能是 `run` 或 `unsupported`。`unsupported` 只限上游 demo 沒有該後端的 shader，或所用 API 只存在於另一後端，並附上游檔案為證。
- rpixi 的格子只能是：
  - `full`：內容與行為相同。
  - `adapted`：畫面、物件數與互動相同，只替換依賴。寫明替換了什麼，由複核者逐筆確認。驗證與性能統計照常計入，報告加註。
  - `n/a`：該平台做不到，或畫面內容必須不同。逐筆附理由並經使用者同意。未過門檻、缺素材或時間不足都不是理由。
- 預計的 `adapted`：
  - Canvas 2D renderer，改用 rpixi 現有後端。
  - three.js，以自訂 Mesh 畫同一個 3D 物件。
  - GSAP（21 個 demo 用到），自行實作相同的 easing 與時間軸，不移植其原始碼。
  - DropShadowFilter，移植，MIT。
  - 桌面上原本由 HTML 控制項操作的 demo，改由輸入腳本直接操作。
  - 桌面影片，使用預先取出的影格。
- `html-source_interactive_form`：Web 端先試以 SVG `foreignObject` 把表單畫成貼圖，做不到再列為 `n/a` 候選。PixiJS 端須啟用瀏覽器的 HTML-in-Canvas 功能，W2-D 先確認鎖定的 Chrome 能執行。
- 預計的 `n/a` 候選：R-N 的 `dom-container_html_text-area` 與 `html-source_interactive_form`。W2-D 盤點後，由主 session 一次詢問使用者。
- 所需功能若不在任何里程碑內，由主 session 補進計畫。

rpixi 端放在 `examples/demos/**`，每個 demo 一個模組，同一份程式碼在桌面與 Web 執行。`offscreen-canvas` 在主執行緒使用 OffscreenCanvas，要支援；在 Worker 執行仍不做。碰撞等逐步累積的狀態用 f64，與 JS 一致。上游 demo 改寫全域預設值（例如 `Filter.defaultOptions`）時，rpixi 端改為逐物件設定；rpixi 不提供全域可變預設值。

後端：外層一律覆寫 `preference`，並以 renderer 回報的實際後端為準，不符即失敗。下列 8 個的 P-GPU 為 `unsupported`：`filters_custom-shader_glsl`、`filters_custom_interactive_blending`、`mesh_custom_texture_uv`、`mesh_shared-shader`、`mesh_shared-geometry`、`mesh_multipass_shader_effects`、`mesh_shader-toy`、`three_basic-integration`。它們的 R-GPU 與 R-N 改與 P-GL 比對畫面；R-GPU 的性能照量並列出，但不計入 WebGPU 的統計。

上游有 12 個 demo 的 WGSL 本身有誤，在 WebGPU 無法正確顯示（官網預設 WebGL，所以平常看不到）：共用 `setup` 的 11 個，`DustMotesFilter` 的 uniform 變數名與資源鍵不符；`mesh_custom_shader_geometry`，同一檔內兩個進入點同名。外層只在 WebGPU 時對它們套用最小修正：
- 只更名，不改任何計算（含 JS 端對應的 `entryPoint` 字串）；「原字串 → 新字串」記在 `tests/demos.toml`，原字串出現次數不符即失敗。
- 修正後的 P-GPU 須與逐字執行的 P-GL 通過下方的比對門檻，並保留一項測試，證明不修正時 WebGPU 確實報錯。共用 `setup` 的 11 個另受下一段的陰影錯誤影響，比對時再加上該段的驗證用修正。
- 這些格子仍記為 `run`，另加 `patched` 標記，性能統計照常計入，並另列排除它們後的結果。報告與 `benchmarks/DEMOS.md` 註明非逐字執行、改了哪些字串，以及錯誤在 demo 的 shader，不在 PixiJS 引擎。
- 其他 demo 若發現同類錯誤，逐筆由主 session 核可。

pixi-filters 6.1.5 的 `KawaseBlurFilter` 在同一幀的多趟模糊之間重複改寫同一個 uniform，WebGPU 每一趟都只用到最後一個值，因此 `DropShadowFilter` 的陰影比 WebGL 窄。受影響的有 16 個 demo：上述 11 個，以及 `gsap_animation_basic`、`_confetti`、`_keyframe`、`_timeline` 與 `gsap_physics`：
- 性能照原樣量，不修正。畫面比對改用下一條修正後的 P-GPU 截圖。各趟的工作量不變，所以 P-GPU 與 R-GPU 的性能照常計入 WebGPU 的統計。
- 以測試證明差異只來自這一點：16 個 demo 逐一驗證，讓每一趟使用各自的 uniform 後，P-GPU 須與 P-GL 通過比對門檻。這個修正只用於畫面比對，不用於性能測試。
- rpixi 移植 `DropShadowFilter` 時，每一趟使用各自的 uniform。
- 報告註明這項差異與原因：PixiJS 在 WebGPU 對同一個 UniformGroup 每幀只保留最後一個值，內建的 `BlurFilter` 已自行避開，pixi-filters 6.1.5 沒有配合。

PixiJS 的 `SoftLightBlend` 在 WGSL 把 `select` 的兩個分支寫反，與 GLSL 不同，影響 `container_blend-modes_comparison`。rpixi 三個後端都採用 GLSL 的公式，記入 `docs/DEVIATIONS.md`。這個 demo 比照陰影錯誤處理：以測試證明只對調兩個分支後，P-GPU 與 P-GL 通過門檻；畫面比對用修正後的 P-GPU，性能量原樣並照常計入。

除上述修正外，PixiJS 端逐字執行上游原始檔，只在外層（`tests/demos/**`）接管下列項目：
- `pixi.js` 匯出的 `Application`：覆寫 `preference`，並供放大時共用 renderer。
- 時間：`performance.now`、`Date.now`、`requestAnimationFrame`、`setTimeout`、`setInterval`，每步 1/60 秒，素材載入完成後才開始計步。PixiJS、GSAP、GIF 因此同步。影片驗證時每步設定 `currentTime` 並等待 `seeked`。
- `Math.random`：固定種子，demo 模組載入前重設；兩端呼叫順序相同。
- 只在比對用的截圖中：兩端的 2D canvas 一律設 `willReadFrequently`，固定由 CPU 點陣化；例外是 SVG 點陣化比對的第 (2) 項，須另取一張不設此選項的 GPU canvas 貼圖。PixiJS 端的 `fillText` 與 `strokeText` 先以黑色畫在暫存 canvas，再以 `source-in` 套用原本的填色（純色、漸層或 pattern），最後照原本的 alpha、混合模式與陰影畫回；含 emoji 的字串不套用。性能測試都不設。
- 指標與鍵盤輸入由腳本送出。畫布 1280×720、DPR 1。
- 網路請求一律由本機檔案回應，缺檔即失敗，執行時不連外網。`text_web-font_google` 所載入的 `webfont.js` 由外層以自寫的等效程式回應，只等待本機字型就緒。
- 字型：兩端使用同一份檔案。demo 自帶字型用原檔；系統字型對應到可再散布的替代字型（Arial 用 Arimo，Courier New 用 Cousine，其餘列表）。PixiJS 端以同名 `@font-face` 提供，demo 開始前載入全部字重；`sans-serif` 等泛型名稱在設定 canvas `font` 時換名。Dotrice（WOFF）與 Crosterian（WOFF2）兩端都直接載入原檔。報告註明字型與官網不同。

決定性的驗收：PixiJS 同一組重跑兩次，所有截圖逐像素相同。

比對：
- 截圖：靜態 demo 一張；有動畫者至少三個時間點；有互動者每個步驟後一張。PixiJS 端每次即時產生，不提交截圖。
- 配對：R-GPU 與 R-N 對 P-GPU；受陰影或 soft-light 錯誤影響的 17 個 demo，用套上驗證用修正的 P-GPU 截圖。R-GL 對 P-GL 與 P-GPU（同樣用修正後的）兩張截圖的範圍：每通道低於兩者較小值或高於較大值超過 4 階才算超出，因為 wgpu 在 WebGL2 的繪製方向與 PixiJS 上下相反，邊緣取樣不同。P-GPU 為 `unsupported` 的 8 個，三端都只對 P-GL。
- 門檻：每通道容差 4。超出容差的像素數不得高於「PixiJS 截圖中與背景不同的像素數」的 0.6%，下限 20 px。
- 逐節點檢查：在 PixiJS 端逐一隱藏每個可見的非文字節點並重畫，隱藏前後超出容差的像素即該節點的範圍；rpixi 在每個範圍內超出容差的像素不得超過一半。範圍不足 20 px 的節點合併成一組檢查。葉節點超過 200 個時，以固定間隔取 200 個。葉節點量不到變化時（例如已快取），改隱藏其父容器；仍量不到者，由複核者看圖。
- 另外，以 16 px 為間隔取 32×32 區塊（相鄰區塊重疊），任一區塊內超出容差的像素不得超過 25%，避免漏掉整個小物件。例外由主 session 核可並附理由，不得依 rpixi 的輸出放寬。
- `sprite_svg` 與 `sprite_svg_custom-data` 的 R-N 標為 `adapted`，以 `resvg` 取代瀏覽器的點陣化。兩者的邊緣反鋸齒不同，所以分兩項驗收，都須通過：(1) 只在比對時改用 Chrome 點陣化的同一張貼圖，R-N 須通過上面全部規則；(2) `resvg` 的貼圖須與 Chrome 的 GPU canvas（不設 `willReadFrequently`，即 PixiJS 的實際路徑）大小相同。兩者換成預乘值，以 8×8 區塊取平均，右側與下方不足 8 px 的部分併入前一個區塊；區塊的差取四個通道中最大者。有無邊緣只由 Chrome GPU canvas 的圖判定：區塊內任一像素與周圍 8 個像素之一（含相鄰區塊的）有通道相差超過 16，該區塊即有邊緣。對比超過 16 的細線算有邊緣，每像素變化不超過 16 的漸層與淡色圖形算沒有邊緣。(a) 沒有邊緣的區塊，差 ≤ 4。(b) 有邊緣的區塊，另取同一檔案在 Chrome CPU canvas（`willReadFrequently: true`）的區塊平均，計算 `resvg` 的平均到這兩個 Chrome 平均所夾區間的距離：每個區塊 ≤ 7，全部有邊緣區塊的平均 ≤ 1。整張平移 0.5 px 與 1 px 都須不通過。含 `<text>` 的檔案不套用 (a)、(b)，改查貼圖大小與文字範圍。複核者一律並排看圖，並特別注意筆畫寬度與小圖形，這兩者的小差異無法由數字判定。視覺場景 `graphics-svg-texture` 與 `svg-decimal-resolution` 的 Metal 若因同一原因超過嚴格守門，比照第 (2) 項。第 (2) 項由 `crates/rpixi/tests/compare-svg.mjs` 檢查，`scripts/check.sh` 在 macOS 上會執行它。
- 執行狀態：任一端在執行期間有錯誤、裝置或 context 遺失、實際後端不符、結果檔缺漏，或畫面為單一顏色（隱藏文字的那張，若 PixiJS 的也是單一顏色則不算），該格即失敗；比對工具須自行檢查，不得只看圖片。
- 自我檢查：以空白畫面代入必須不通過；內容有變化時，以前一張截圖代入也必須不通過。只移除文字、移除文字後方的物件、整塊塗滿雜訊，也都必須不通過。
- 文字：兩端每張截圖另交一張隱藏全部文字節點的圖，以 `renderable = false` 隱藏，不用 `visible`。這張不豁免任何區域，照上面全部規則。有文字的那一張，文字節點的 bounds 以外照上面的規則；有濾鏡的文字，範圍加上濾鏡的 padding；整頁截圖比照畫布。bounds 內另外判定：
  - 使用預製字型（XML、fnt）的 BitmapText 不套用文字規則，照一般節點比對。
  - 字串、字型（family、字重、斜體）、字級、行數、填色（漸層與 pattern 含色標、方向與變換）、描邊、陰影、標籤樣式、alpha 與 tint 相同；位置差 ≤ 2 px，寬高差 ≤ 5%。
  - 以兩張圖每像素最大的通道差為筆墨量：總量差 ≤ 25%；筆墨量最大的 10% 像素（至少 20 個），平均顏色每通道差 ≤ 40。
  - 色相：取上述 10% 像素因文字而產生的平均改變量（各通道帶正負號），將 rpixi 的乘上一個係數，使兩者差的平方和最小，之後每通道差 ≤ 5。只用於填色為純色、沒有標籤樣式，且文字背後顏色一致的文字：PixiJS 隱藏文字的截圖在這些像素內，每通道最大與最小值相差 ≤ 32。
  - 字形：每段文字的筆墨圖各自除以總量，做 3×3 模糊，在 ±2 px 內取最小差異，≤ 0.12；差異為兩圖絕對差總和的一半。
  - macOS 的 Chrome 會依文字顏色改變筆畫粗細，rpixi 不會，所以 PixiJS 端比對用的截圖改以黑字的字形上色。以測試證明這項修正只影響粗細：黑字套用前後每通道差 ≤ 1；其他顏色、漸層與描邊，在字形完全覆蓋的像素差 ≤ 4。未修正的截圖也保留，報告逐段列出 rpixi 對原樣 Chrome 的筆墨量比，不列入通過條件，並記入 `docs/DEVIATIONS.md`。
  - 上列數值已定案並凍結（2027-01-01），不得依引擎的結果放寬。依據：以 `rpixi-text` 的字形代入全部含文字的 demo，兩個後端、全部截圖，字形維持原位或左右偏移 1/8 與 1/4 px，全部通過；最大值為顏色 35.8、色相 3.3、字形 0.100，筆墨量比 0.79–1.00。環境為 macOS 26.4.1、Chrome for Testing 159.0.8154.112；更換 Chrome 或 macOS 版本後先重做校準（腳本在 `.tools/demos-calibration/`，不進版控），超出上述最大值時回報主 session。整段文字偏移半個像素會不通過，應修正 rpixi 的版面取整，不調整門檻。
  - 人工看圖：文字占內容一半以上的 demo，由複核者逐張並排看圖。另外必看 `text_filters_cartoon`（濾鏡重新上色，測不到錯字與偏色）與 `text_alignment`（測不到圖形與文字的前後順序）。
  - 繪製階段的 alpha 小誤差與漏畫陰影，在單一 demo 內可能測不到，由 M4 的 Text 測試補上：同一段文字在透明背景以 alpha 1 與 0.5 各畫一次，後者每像素的預乘值為前者的一半，差 ≤ 1；有無陰影各畫一次，差異須出現在陰影的位置。
- 本機檢視頁：選一個 demo 即可並排、同步播放兩端，供人工檢查。

素材與公開 repo：
- `scripts/fetch-reference.sh` 另取得：官網 repo 的 demo 與 `static/assets/standard/`、`chew.gif`（鎖定上述 commit）、Snippet 與替代字型，以及上游 lock 檔中的 gsap 3.14.2、pixi-filters 6.1.5、three 0.182.0。沒有版本可鎖的檔案記錄 SHA-256。全部放在已忽略的目錄，不提交。
- `mesh_shader-toy` 的 shader 取自 Shadertoy，沒有相容的授權，只在本機使用：WGSL 以資料檔載入，缺檔不影響建置。官網 repo demo 中的長段文字，比照辦理，以本機資料檔載入，不提交。其餘 demo 逐檔查來源，規則同第 6 節。

性能：見第 8 節「官網 demo」。

## 5. 風險

| 風險 | 對策 |
|---|---|
| WASM 體積過大 | W1 實測只含 sprite 的 spike，gzip 後含 JS：WebGPU 加 WebGL2 約 0.82 MB，WebGPU-only 約 0.13 MB；完整文字功能約再加 0.5 MB。依第 4 節每個里程碑重量。M1（2027-01-01，W2-P 新增專用 profile 之前的 release 設定）：sprite 應用 WebGPU 加 WebGL2 1.06 MB、WebGPU-only 0.40 MB，前者加文字功能 1.25 MB，當時的 7 個 demo 全部 1.32 MB |
| WebGL2 與 WebGPU 行為差異 | 兩者都逐場景驗收。上游自己就有 5 個場景的兩後端基準圖互相矛盾（cube-texture、mrt-render-to-mip-level、multiple-render-targets、non-premultiplied-alpha、render-to-cube-face-depth），採用哪一張以 `scenes.toml` 為準 |
| MSAA 深度複製在 wgpu WebGL2 後端可能無法重現 | 由 M6 確認並回報 |
| wgpu 約每季一個大版本 | 鎖定版本；型別限制在 render crate |
| Basis 轉碼依賴外部轉碼器 | M5 評估純 Rust 的 `basisu`；不可用時先支援不需轉碼的格式並回報 |
| 效能未必優於 JS | 不預先宣稱；以第 8 節的結果為準，較慢的項目照實列出 |
| 官網 demo 用到計畫外的功能 | W2 開工時就完成盤點，缺的功能當下補進里程碑；每個里程碑驗收時先移植幾個，提早發現缺口 |
| 公開 repo 洩漏內部資訊或違反第三方授權 | 每次推送前依 6.2 檢查 |

## 6. 工作方式

- 主 session 只負責派發、查核與合併決策，不寫實作碼。
- 每條工作線由實作子代理完成，再由另一個子代理獨立複核；未過則退回修正。
- git：`main` 只放通過複核的內容，每條工作線用獨立分支與 git worktree。只推送 `main`，規則見 6.2。
- 上游原始碼與基準圖只作參考與測試資料，移植的檔案保留 MIT 版權聲明。上游檔案若註明改寫自其他專案，移植者要查明原授權並加入 `THIRD_PARTY_NOTICES.md`；查不到或與 MIT 不相容者，依數學定義自行重寫，不逐行移植。複核者逐檔檢查。
- 盡量與上游一致。上游做得到、計畫也沒有排除的，仍要做到；上游做不到的可以不做，除計畫已列的項目（例如桌面平台、中文換行模式）外，不增加上游沒有的功能。上游會拋例外、卡死或耗盡記憶體的輸入，rpixi 改為回報錯誤或略過，不得 panic 或卡死，並記入 `docs/DEVIATIONS.md`。確定是上游錯誤，且能順手修正（改動小、不影響畫面基準、不改變公開行為的意義）時，直接修正並記錄在 `docs/DEVIATIONS.md`，由複核者確認；費工或有風險的，保持與上游相同。已核可：(1) `getFastGlobalBounds` 對巢狀 render group 重複套用變換；(2) 擷取畫面時三個後端一律回傳未預乘的 RGBA（上游 WebGL 的 `getPixels` 不做反預乘），來源本來就未預乘的貼圖不再除一次。(2) 由 W2 (b) 實作時補入該文件。(3) `onRender` 階段才首次掛上的回呼，一律從下一幀開始執行；(4) 派發途中被移除的 listener 不再執行，執行中的 handler 與 `onRender` 不會被遞迴呼叫。(5) `onRender` 拿不到 renderer，在其中呼叫 `Scene::update` 會回報錯誤。(6) soft-light 在三個後端都用 GLSL 的公式。(3) 至 (5) 不是上游錯誤，而是上游行為不一致或與 DOM 不同，經個別核可。

已知要處理的間接來源：

| 上游檔案 | 來源 | 處理 |
|---|---|---|
| `Polygon.contains`（W0 已移植） | `point-in-polygon`，MIT | 補聲明 |
| `buildAdaptiveBezier`、`buildAdaptiveQuadratic` | mattdesl 套件（npm 標示 BSD-3-Clause）、antigrain 2.4 | 加聲明 |
| `buildArcTo` | fxcanvas，授權未查到 | 重寫 |
| `roundShape` | Stack Overflow，CC BY-SA | 重寫 |
| `ColorMatrixFilter`、`NoiseFilter` | glfx.js；前者另有 Stack Overflow | 前者的 hue 重寫，其餘加聲明 |
| DDS 解析、mipmap 與 Basis／KTX2 worker | DirectXTex、web-texture-tool | 查明後加聲明 |
| `earcut`（PixiJS 的相依套件） | mapbox/earcut 3.0.2，ISC | 移植，加聲明 |

### 6.1 平行實作

規則：
- 每條工作線只改自己的檔案範圍。需要改共用介面時停下來回報，由主 session 協調。
- 多個 crate 共用的依賴版本在 W0 定於根 `Cargo.toml`；只有單一 crate 用到的，以 `=` 版本寫在該 crate 自己的 `Cargo.toml`。新增依賴要在回報中列出。`Cargo.lock` 衝突以 rebase 後重新產生解決。
- 每條負責驗收的工作線，另擁有 `tests/visual/scenes/<里程碑>/**`。各里程碑的模組由 W1 (b) 預先建立並宣告，之後不改共用登記檔；`scenes.toml` 與 `upstream-tests.toml` 的修改由主 session 核可。M6 在 `scenes.toml` 與場景目錄中分成 `M6a`、`M6b`，各歸一條工作線；兩者都通過才算 M6 完成。
- 同時進行的實作工作線以 4 條為上限。
- 合併逐條進行：複核通過、rebase 到最新 `main`、重跑完整檢查後才合併。
- 凡改動 `crates/`、`examples/demos` 的共用部分或 wgpu 版本的線，rebase 到最新 main 後、合併前，須執行 `node tests/demos/run.mjs ports`，全部已移植的 demo 在 R-GPU、R-GL、R-N 都通過，並在報告附上最後一行統計；有任何一格失敗就不合併。PixiJS 端的圖不在或過期時，先執行 `run.mjs pixi`。

| 波次 | 工作線與檔案範圍 | 前置 |
|---|---|---|
| W0 | 單一子代理：workspace、鎖定版本、各模組空檔與 `lib.rs` 宣告；math、color、bounds、shapes 完整實作 | 計畫通過 |
| W1 | (a) 三後端 spike：`rpixi-render/**`、`examples/spike/**`；(b) 比對工具、瀏覽器執行器、`scenes.toml`、`upstream-tests.toml`：`tests/visual/**`、`tests/upstream-tests.toml`、`scripts/fetch-reference.sh`；(c) Spine 可行性：`rpixi-spine/**`；(d) 文字可行性：`rpixi-text/**` | W0 |
| W1.5 | (a) 整合與 M0 驗收：以 W1 (a) 現有的公開 API 實作比對工具的 `Engine`，場景定義於 M0 模組；處理合一 skrifa 版本、文字 feature、共用的 `wasm-bindgen-test`、把自我測試納入 `scripts/check.sh`。範圍：`tests/visual/**`、根 `Cargo.toml`、`Cargo.lock`、`scripts/check.sh`、各 crate 的 `Cargo.toml`、`rpixi-text/src/**`。(b) 凍結介面：`rpixi-core/src/{interface,scene,hit_test,graphics}/**`、`rpixi-render/src/{stats,registry}.rs`、`rpixi/src/events/**`，以及 core、render、facade 的 `lib.rs`；不改 W1 (a) 既有函式的簽名，所以 (a) 不必等 (b) | W1 全部 |
| W2 | (a) `rpixi-core/src/{scene,hit_test}/**`；(b) `rpixi-render/**`，含共用的 shader 資源綁定 `rpixi-render/src/shader/**`，並實作 `RenderStats` 與資源登記表、偵測 context 遺失，且能由貼圖庫的來源資料重建；(c) `rpixi-core/src/graphics/**`；(d) `rpixi/src/assets/**` | W1.5 |
| W2-D | 與 W2 平行，不寫引擎程式，不計入 4 條上限。範圍：`tests/demos.toml`、`tests/demos/**`、`scripts/fetch-reference.sh`、`examples/demos/**`、根 `Cargo.toml` 的成員一行與 `Cargo.lock`。沿用 `tests/visual/driver/**`，需要修改時回報；`scripts/check.sh` 由 W2.5 接上 | 計畫 v12 通過；建立 `examples/demos/**` 與修改根 `Cargo.toml` 要等 W1.5 合併 |
| W2.5 | 單一子代理：M1 整合與驗收，並記錄 sprite 場景的初步幀時間，供日後發現效能退步；另移植至少 3 個 demo 並通過驗證 | W2 |
| W2-P | 與 W2.5 平行。範圍：`rpixi-render/src/{gpu,batch}/**`、`rpixi-render/src/renderer/record.rs`、`rpixi-render/src/buffer.rs`、`rpixi-render/src/shader/mod.rs`、`rpixi-render/tests/gpu/**`、`rpixi-core/src/interface/contract/sprites.rs`、`examples/spike/**` 的量測工具、根 `Cargo.toml` 的 profile。wgpu 的 WebGL2 後端不比對既有狀態，draw call 多時落後 PixiJS。(1) 在 rpixi 自己使用的 WebGL2 context 上過濾重複的狀態呼叫，不維護 wgpu 的分支。只過濾列明的高頻呼叫，其餘原樣通過；每次送出前清空記錄，context 遺失、還原或換 renderer 時重設，同一 context 不重複安裝；不用 `eval` 或 `Function::new`。另設檢查模式：每個 draw 前查詢真實的 GL 狀態，須與記錄一致。(2) 評估靜態批次使用 render bundle。(3) 縮短大量 sprite 換貼圖的時間：在 `InstructionSet` 新增只供 core 內部使用的方法（`pub(crate)`），由場景直接改寫 sprite 的四邊形、UV 與貼圖，省去建立並逐項檢查整份 `ElementDesc`。變更仍記入同一份 `Changes`，公開介面與 batcher 的讀取方式不變。可另改 `rpixi-core/src/interface/instruction/**`、`rpixi-core/src/scene/{frame,sprite,sprite_textures,dependencies}.rs` 與 `docs/INTERFACES.md` 的對應數字，core 的其他檔案不在範圍內。量測場景使用正式的 `Scene`，加入 `examples/spike/**`：10,000 個 sprite 每幀換來源、換圖集區塊、保持設定的寬高，共三種。目標是整幀 CPU 時間（換貼圖、`Scene::update`、`Renderer::render`）不超過 PixiJS（換貼圖、`render()`）的 1.05 倍，兩端都在 WebGL2 與 WebGPU 量，並註明建置設定。只更新的時間另列，不作為門檻。(4) 評估各 crate 分別設定 `opt-level`；profile 與 `[patch]` 一樣只在最上層 workspace 有效，建議值寫入 README。驗收：像素測試在三個後端通過，WebGL2 另在檢查模式與關閉過濾時各跑一次，畫面都相同。(3) 另須通過隨機場景測試 20,000 個種子（`RPIXI_SEEDS=0..20000`，release）。改動前後交錯量 3 次取中位數，三種換貼圖的更新時間都要縮短，100,000 個 sprite 靜態與全部移動不得變慢 5% 以上，否則不合併這一項。「64 貼圖靜態」「混色交錯」「每批 2 貼圖」三個場景與 PixiJS 交錯量 3 次取中位數，WebGL2 每幀吞吐時間不超過 PixiJS 的 1.05 倍，WebGPU 不比原本慢 5% 以上；CPU 時間一併記錄。未達標時列出差距與原因，由主 session 決定是否接受 | W2 (b) 合併；(3) 另須等 W2 (a) 合併 |
| W3 | (a) M2：`rpixi-render/src/graphics/**`、`rpixi-core/src/graphics/**`；(b) filter、混色、cacheAsTexture：`rpixi-render/src/{filter,render_group}/**`；(c) 排版與字型解析：`rpixi-text/**`；(d) 事件、Application、ticker：`rpixi/src/{events,app}/**`、`rpixi/tests/**`、`rpixi/Cargo.toml`、`rpixi-core/src/hit_test/**` | (c)、(d)：W2.5；(a)、(b)：W2.5、W2-P |
| W3.5 | (a) mask 與 M3 驗收：`rpixi-render/src/{mask,filter,render_group}/**`；(b) 文字渲染與 M4 驗收：`rpixi-render/src/text/**`、`rpixi-text/**`；(c) 性能測試工具：`benchmarks/**`（可改根 `Cargo.toml` 的成員與 `scripts/check.sh`）；完成 harness，以及 sprite、巢狀樹、混色、Graphics、filter、hit test、mask、Text、BitmapText 場景的兩端實作，並預先建立其餘場景的目錄 | (a)：W3 (a)、(b) 與 (d) 的裝置遺失恢復；(b)：W3 (a) 與 (c)，(c) 含可變字型的字級軸（opsz）；(c)：W3 (a) 與 (d) 的事件部分 |
| W4 | (a) M6a 物件與工具：TilingSprite、NineSliceSprite、ParticleContainer、culling、prepare、GC、math-extras、SVG 匯出；(b) M6b Mesh 與材質：Mesh、Rope、Plane、PerspectiveMesh、自訂 Shader 的公開 API、MRT、3D／array／cube 貼圖；(c) M8；(d) M5 其餘與 M5 驗收：AnimatedSprite、壓縮貼圖、小遊戲，以及 demo 共用模組 `examples/demos/src/common/**`（easing 與 easeEach、含標籤、`call`、`defaults` 與相對位置參數的 timeline、stagger 含 amount、keyframe、yoyo、repeatDelay、set、from、fromTo 與 immediateRender、quickTo、函式值與 random、getProperty、restart／paused／kill／timeScale、onUpdate／onComplete、PixiPlugin 屬性、Physics2D、Inertia、DropShadowFilter、DustMotesFilter，以及 1280×720 設計尺寸的共用 `setup`；後兩者以 PixiJS repo 的 MIT 版本 `examples/shared/` 為準，不取官網 repo 的版本）。各線在 `benchmarks/scenes/<名稱>/**` 補上兩端場景：(a) ParticleContainer、TilingSprite、NineSliceSprite；(b) Mesh；(c) Spine。mask、Text、BitmapText 由 W3.5 (c) 完成 | 見下方「W4 各線的範圍」 |
| W4.5 | (a) M9：GIF、HTMLText、DOM 疊層、accessibility、VideoSource。官網 demo 三線，範圍為 `examples/demos/src/<分組>/**`（objects、content、effects，依 `tests/demos.toml` 的 `group`）：(b) gsap，以及其餘 graphics、container、sprite；(c) text、events、assets、文件頁與官網 repo 的 demo；(d) mesh、filters、rendering、misc，以及所有依賴 M9 的 demo。未列的類別由主 session 平衡數量。引擎缺陷由主 session 指派給其中一線修正，不另開第五線 | W4 |
| W5 | MD 驗收（全部 demo 重跑一次），接著 M7 | W4.5 |
| W6 | M10：由未參與調校的子代理單獨執行，期間不得有其他工作線在跑 | W5 |

W2-P 進行期間，W2.5 不改 W2-P 範圍內的檔案，需要修改時回報。兩線的性能量測不得同時進行，量測時也不得有其他建置。W3 (c)、(d) 提早開工時也一樣：不改 W2-P 範圍內的檔案。純 CPU 的建置與測試優先放到別的機器；W2-P 要量測時由主 session 通知，暫停本機的建置、測試，以及 `run.mjs ports` 等用到 GPU 或 Chrome 的工作。(d) 的裝置與 context 遺失恢復會走到 W2-P 正在改的 `rpixi-render/src/gpu/webgl.rs`，排在 W2-P 合併後再做，其餘項目可先做。sprite 場景的初步幀時間由主 session 指派，在 W2-P 合併後、W3 (a) 與 (b) 合併前量完。

W3.5 各線依自己的前置分別開工，不等 W3 全部合併：
- 等 W3 (b) 合併後才做：(b) 中套用 filter 或進階混色的文字與 M4 驗收；(c) 的混色與 filter 場景，以及 R-N 的 GPU 時間。文字的整塊合成使用現有的 `EmitContext::begin_isolated`，可以先做。
- W3 (b) 合併前，(b)、(c) 在 `rpixi-render/src/**` 只改 `text/**` 與下一項的登記處，也不改 `tests/visual/src/**` 與 `examples/spike/**`，需要修改時回報。
- (a)、(b) 可在 `rpixi-render/src/renderer/mod.rs`、`rpixi-render/src/lib.rs`、`rpixi-render/tests/gpu/main.rs` 與 facade 的 `lib.rs` 加登記與匯出，在 `rpixi-render/tests/gpu/**` 新增自己的測試檔，在 `scripts/check.sh` 加入自己里程碑的場景，並修改自己移植的 demo 檔，以及 `docs/INTERFACES.md`、`docs/DEVIATIONS.md` 的對應段落。
- (a) 另可為了 scissor、stencil、alpha 與 color mask 修改 `rpixi-render/src/{batch,graphics,shader,target}/**`、`rpixi-render/src/registry.rs` 與 `rpixi-render/src/renderer/record.rs`。`CustomPipe`、`FilterPipe` 與它們的 context 只能新增欄位或方法，既有內容不變。
- (b) 的 Text、BitmapText、SplitText 以 `View` 實作，放在 `rpixi-text`，經 `Custom(Box<dyn View>)` 使用。`rpixi-render/src/text/**` 只放 GPU 端，例如單通道 atlas 與 SDF／MSDF 的 `BatchMaterial`；兩個 crate 互不依賴。共用的材質 id 以常數加在 `rpixi-core/src/interface/material.rs`，該檔其他內容不變。
- (b) 另可修改 `rpixi/src/assets/**` 的字型載入、`rpixi/src/app/{mod,context}.rs`（登記 atlas 與點陣字型等共用資源，等裝置遺失恢復合併後再改）、`examples/demos/src/player/texts.rs`、`rpixi-render/Cargo.toml`、`rpixi/Cargo.toml` 與 `Cargo.lock`。另補測試：裝置遺失並恢復後，文字畫面與之前相同，三個後端都跑。
- (c) 沿用 `tests/visual/driver/**` 與 `examples/spike/harness/**` 中已驗證的量法，後者複製到 `benchmarks/**` 再改；另可修改 `Cargo.lock`。draw call 計數須包含有索引、無索引、instanced 與 render bundle 內的呼叫，並與 `RenderStats` 核對。R-N 的 GPU 時間須在 `rpixi-render` 建立 render pass 的地方加上預設關閉的 timestamp，與 (a) 改到同一批檔案，先後由主 session 安排。這一波只證明工具正確、兩端畫面相同，不發表正式結論；量測時段由主 session 安排，期間暫停本機其他建置與 GPU 工作。

W4 各線的範圍（依 W3.5 (b) 合併後的程式碼）。(c)、(d) 可立即開工，不依賴性能工具第二段；有兩項等 W3.5 (a) 合併後才做：(c) 被 clipping 裁切的 slot 物件（attachment 本身由 CPU 裁切，不受影響），以及 (d) 的 `StencilMaskPipe` 延後案例與 M5 驗收。(a)、(b) 會改渲染器的共用檔案，等 W3.5 (a) 與 W3.5 (c) 對 `rpixi-render` 的修改都合併後開工。
- 共同：新物件的 CPU 端放在 `rpixi-core/src/objects/**`（新目錄，第一個合併的線建立 `mod.rs`，每條線只加自己的一行），以 `View` 實作，經 `Custom(Box<dyn View>)` 使用；AnimatedSprite 例外，見 (d)。各線可在 `rpixi-render/src/renderer/mod.rs`、`rpixi-render/src/lib.rs`、`rpixi-core/src/lib.rs`、facade 的 `lib.rs` 與各測試的 `main.rs` 加登記與匯出；在 `rpixi/src/app/{mod,context}.rs` 加登記、自己功能的選項與呼叫點；修改所用 crate 的 `Cargo.toml`、`Cargo.lock` 與根 `Cargo.toml` 的成員一行；在 `scripts/check.sh` 加入自己的里程碑場景與建置；新增自己的測試檔，修改自己移植的 demo 檔，以及 `docs/INTERFACES.md`、`docs/DEVIATIONS.md`、`THIRD_PARTY_NOTICES.md` 的對應段落。`rpixi-core/src/interface/**` 只能新增型別、方法、列舉項與欄位，既有簽名不變，並同時補好所有使用處；新增前先告知主 session，由主 session 通知其他線。
- 重疊檔案的先後：`rpixi-core/src/interface/texture/{format,library}.rs` 與 `rpixi-render/src/texture/{format,mod}.rs` 由 (d) 先改，壓縮格式與上傳獨立成一次合併，(b) 在那之前先做 Mesh 與 Shader。`rpixi-render/src/registry.rs` 與 `shader/**` 由 (b) 負責，(a) 只改其中的回收策略。TilingSprite 與 Mesh 共用的 TextureMatrix（含 clampOffset、clampMargin）由 (a) 先做並單獨合併，(b) 沿用。其餘由後合併的一方 rebase。
- (a) M6a：`rpixi-core/src/objects/{tiling,nine_slice,particles}/**`、`rpixi-core/src/scene/culling.rs` 與它在 `scene/{mod,node,frame,properties,query}.rs` 的接點、`rpixi-core/src/math/**`（math-extras，以 feature 或擴充 trait 提供）、`rpixi-core/src/graphics/svg/**`（匯出）、`rpixi-render/src/{tiling,particles,prepare}/**`、`rpixi/src/app/prepare.rs`（依 ticker 分批上傳的佇列），以及 `rpixi-render/src/{registry,owner}.rs` 與 `rpixi-render/src/{texture,graphics,shader,batch}/**` 的回收策略、`benchmarks/scenes/{particles,tiling,nine-slice}/**`。culling 每幀在 `Scene::update` 之前執行，由 `AppOptions` 開啟；照上游，被剔除的節點仍計入 bounds，也仍可被點中，須有測試。
- (b) M6b：`rpixi-core/src/objects/mesh/**`、`rpixi-render/src/{mesh,shader,target}/**`、`benchmarks/scenes/mesh/**`；`rpixi-render/src/texture/**` 中 3D、array、cube、深度、整數與 rg11b10ufloat 格式、貼圖檢視與局部更新所需的部分；為了多個顏色附件、深度附件、flipY，以及畫進指定 mip、layer 與 slice，另可修改 `rpixi-render/src/registry.rs`、`rpixi-render/src/renderer/{record,screen}.rs`、`rpixi-render/src/render_group/**`、`rpixi-render/src/batch/pipeline.rs`、`rpixi-render/src/graphics/pipeline.rs` 與 `rpixi-render/src/filter/{pass,run}.rs`。`CustomPipe`、`FilterPipe` 與它們的 context 只能新增欄位或方法。
- (c) M8：`rpixi-spine/**`、`examples/spine/**`（桌面與 Web 的播放範例）、`benchmarks/scenes/spine/**`；另可修改 `benchmarks/Cargo.toml` 與 `benchmarks/driver/build.mjs` 的建置選項、`benchmarks/page/index.html` 的 import map、`tests/demos/reference.lock`（加入官方 `spine-pixi-v8` 4.3）。雙色染色的材質與 atlas、skeleton 的資源 parser 都放在 `rpixi-spine`，由它依賴 `rpixi-render` 與 `rpixi`，反向不得依賴。官方素材只放在忽略目錄；由素材產生的圖與數值不提交，比對結果寫成摘要。性能工具以預設關閉的 Cargo feature 編入 Spine；關閉時 demo 與 WASM 體積不受影響。
- (d) M5：`rpixi-core/src/objects/animated_sprite/**`、`rpixi/src/app/animation.rs`、`rpixi/src/assets/**`（ASTC、KTX、KTX2、DDS、Basis）、`rpixi-render/src/texture/**` 中壓縮格式與其上傳所需的部分、`rpixi-render/src/gpu/mod.rs`（向 adapter 要求壓縮貼圖功能）、`rpixi/src/app/extract.rs`（`image`、`base64`、`canvas`、`download`）、`examples/game/**`（小遊戲）、`examples/demos/src/common/**` 與 `examples/demos/tests/**`。壓縮格式的能力取自 `Gpu::features()`，由 App 在 device 建立後以 `Assets::add_detection` 登記。AnimatedSprite 不另做 `View`，而是 `Sprite` 節點加上播放狀態，比照 SplitText 自己持有節點，使遮罩、設定的寬高與換貼圖的快速路徑都沿用 Sprite；自動更新由 facade 以 ticker 的 HIGH 優先序推進，M9 的 GIF 沿用同一機制。Basis Universal 的解碼先做可行性評估：純 Rust、C++ 綁定，或 Web 端沿用上游的做法，比較授權、體積與能否在 wasm32 建置，結論交主 session 決定後再實作。demo 共用模組依 `tests/demos.toml` 列出的需求排序，先做用得最多的部分，並以真正的 GSAP 輸出逐幀比對。
- 每條線都要：對照上游測試（`tests/upstream-tests.toml`，含標給自己的延後案例）、與真正的 PixiJS 做隨機比對、故意改壞測試、裝置遺失後恢復、CPU 時間與 PixiJS 對照（量測時段由主 session 安排），並移植至少 3 個所屬里程碑的 demo。(c) 沒有對應的上游測試與 demo，改以官方 runtime 比對姿勢與頂點，並以 `examples/spine/**` 驗收。

W2 (c) 刪除 SVG 影像模式（`svg/{image,sweep,outline}.rs`、相關測試，以及 `docs/DEVIATIONS.md` 的對應段落），並以自己移植的 earcut 3.0.2 取代 `earcut` crate，由 `rpixi-core` 公開，`rpixi-text` 的評估工具改用同一份。W2 (c) 另可修改 `rpixi-text/Cargo.toml`、`rpixi-text/eval/vector.rs`、`Cargo.lock` 與 `scripts/check.sh`：後者加跑 `rpixi-core` 與 `rpixi-text` 的 release 測試，因為有些錯誤只在 release 出現。其他 crate 有大量純計算的程式時再加入。同時更新 `docs/DEVIATIONS.md` 中 earcut 與工作量上限的段落，寫明步數上限、最壞情況約需的時間與會被略過的圖形；`THIRD_PARTY_NOTICES.md` 改為移植的檔案與 3.0.2 的版權年份。W2 (d) 內建兩個平台的點陣化，應用程式不必設定；`parseAsGraphicsContext` 已在 (c) 合併後接上，`set_svg_backend` 已移除。W2 (d) 另可修改 `rpixi/Cargo.toml`、`Cargo.lock`、`scenes.toml` 與 `upstream-tests.toml` 的 SVG 備註，以及 `scripts/check.sh` 的 `single_version`：`resvg` 的文字功能會帶入另一版 skrifa，改為只檢查 `rpixi-text` 的相依樹。

PixiJS 端的性能場景依官方效能指南撰寫，由複核者確認沒有刻意寫慢。W3.5 與 W4 的驗收線各移植至少 3 個所屬里程碑的 demo（W4 (c) 除外），以便提早發現功能缺口。W5 的調校開始前凍結場景、demo 與 PixiJS 端，之後的修改由主 session 核可。

W1.5 凍結的介面：`NodeId`／`NodeKind`／`View`、InstructionSet 與元素型別、pipe 登記方式、`TextureId`／TextureSource／frame、BlendMode、Effect（mask 與 filter）描述、可自訂頂點格式的 batcher、事件與 onRender 簽名、離屏擷取函式（非同步，帶逾時與遺失錯誤）、renderer 的 destroy、實際後端與 adapter 的回報、貼圖的局部更新與 alpha 模式、錯誤型別、Shader／UniformGroup／Geometry／State 的描述型別（filter、Graphics、Mesh 共用）、`RenderStats`（本幀元素數、draw call、貼圖上傳、緩衝上傳、三角化與 glyph 光柵化次數，以及存活的貼圖與緩衝數）、GPU 資源登記表（建立、觸碰、釋放、最後使用時間，時鐘可注入）；`View` 的執行順序與 `ctx`、元素鍵、區段指令、共用資源表與版本號、節點移除通知；貼圖庫（core 持有 `TextureId` 與 CPU 端來源資料，負責建立、局部更新與銷毀，render 依 id 延遲上傳）；`FillStyle`／`StrokeStyle`（Graphics 與 Text 共用）。

所有 render 模組都經由登記表建立 GPU 資源；W4 (a) 只加回收策略與公開 API。不能依賴 wgpu 的內部計數，WebGPU 後端固定回傳預設值。

凍結分兩級。W2 會用到的型別必須有可編譯的定義與契約測試。事件簽名，以及 filter、Shader、UniformGroup、Geometry、State 的描述先定簽名，W3 開工前可依 W2 的結果修正一次，由 W2.5 執行。`Renderer::capture` 例外，由 W2 (b) 現在修改，範圍限 `interface/renderer.rs`、`testing/recorder.rs` 與對應的契約測試：回傳 `LocalFuture<'static, …>`；返回前完成編碼與 submit，內容以呼叫當下為準；等待期間 renderer 可照常使用；裝置遺失或 renderer 銷毀時回傳錯誤。`InstructionSet` 另由 W2-P 新增一個不公開的方法，既有簽名不變。

共用型別集中在 `rpixi-core/src/interface/**`，W2 各線只能使用，不得修改；W2 (a) 另可在 `interface/error.rs` 新增「`onRender` 中呼叫 `Scene::update`」的錯誤項。W1.5 (b) 另提供記錄指令的假 renderer 與手工建立 InstructionSet 的工具：W2 的 (a)、(c) 用前者測試，(b) 用後者測試，(d) 直接對貼圖庫測試。這些工具放在 `rpixi-core/src/interface/**`，不另設 Cargo feature。比對工具的 `Engine` 改接正式場景圖，由 W2.5 完成。

W1.5 (b) 的完成條件：
- 逐項對照 `rpixi-spine/EVALUATION.md` 與 `rpixi-text/EVALUATION.md` 列出的介面需求，標明由哪個介面滿足，或不採用的理由。
- 以兩個假 view 做契約測試：一個輸出多個帶鍵元素、插入子節點並使用遮罩區段；另一個依共用資源的版本重新排版。
- 桌面測試通過，並能建置 wasm32。

Spine 相關介面依 `rpixi-spine/EVALUATION.md` 的需求凍結。

W2-D 的完成條件：
- 清單與功能缺口齊全，每個 demo 的每一格都有預定狀態。
- PixiJS 端所有 `run` 的格子通過決定性驗收，執行期間沒有 WebGPU 驗證錯誤，且畫面不是空白；並排檢視頁可用。
- 移除 WOFF 轉檔：伺服器以原檔與正確的 MIME 回應 `.woff`、`.woff2`，刪除 `run.mjs fonts` 與轉檔比對測試，並更新 README 與 `demos.toml` 的說明。`toTrueType` 只保留給字元涵蓋檢查。W2 (d) 另可修改 `rpixi-text/EVALUATION.md` 的 WOFF2 段落與 `tests/upstream-tests.toml` 的 Loader 備註，兩處都還寫著不支援。
- 記錄每一步中 GSAP 更新與 PixiJS 繪製的先後，供 rpixi 端照同樣順序執行。
- `examples/demos` 為單一 crate，每個 demo 的空模組都已登記，之後各線不改登記檔。

W4.5 各線的範圍

W4 合併後，由主 session 依 `tests/demos.toml` 的 `group` 和各組仍標為 `Demo::unported` 的模組逐一核對。每個 ID 只交給一線，沿用既有登記。三條 demo 線先做不依賴新介面的部分。

- (a) 負責 M9 引擎與驗收。範圍為 `rpixi/src/{app,assets}/**`、`rpixi/src/lib.rs`、`rpixi-text/src/**` 中的 HTMLText、兩個 crate 的 `Cargo.toml` 和對應測試、`rpixi-render/tests/gpu/**` 中的 HTMLText 測試，以及 `tests/visual/scenes/m9/**`。先分段交付 GIF、VideoSource 與 Web 的 DOM 疊層，(d) 等對應 API 合併後接入。GIF 沿用 W4 的 AnimatedSprite 與 ticker。HTMLText 沿用文字庫與 `text` feature。Web 與桌面共用無障礙樹的角色、名稱和焦點順序。Web 的鏡像層與 DOM 疊層須涵蓋直接以 App 逐幀繪製的用法。
- (a) 按第 1 節逐平台驗收。GIF 在兩端驗載入、影格、延遲、disposal 與卸載。影片在 Web 等待定位後讀回已知影格，桌面驗逐幀上傳。Chrome 驗 DOM 元素隨節點和畫布尺寸改變的位置。無障礙分別驗 Chrome 的 DOM 鏡像和桌面 AccessKit，鍵盤輸入可擴充 `tests/visual/driver/input.mjs` 及 `tests/visual/src/web/input.rs`。HTMLText 每一種標籤以固定字型建立基準圖，三後端比對，另涵蓋 `roundPixels` 與 `secondRenderer` 的延後案例。(a) 負責 M9 的 `scripts/check.sh`、自建圖的 `scripts/prepush-allow.txt` 登記與引擎文件。
- (b) 負責 `examples/demos/src/objects/**` 中剩餘的 container、graphics、gsap 與 sprite。與 (c) 共用 W4 的時間軸、特效及 setup。若兩線需補強共用實作，先交 (b) 在 `examples/demos/src/common/**` 和 `examples/demos/tests/**` 單獨完成並合併。
- (c) 負責 `examples/demos/src/content/**`，含 app、assets、events、文字、粒子、主執行緒的 OffscreenCanvas、文件頁與官網 repo 的 demo。後兩類即使和別組同名也依 group 分派。需要補文字資訊或隱藏文字的支援時，交 (c) 單獨修改 `examples/demos/src/player/texts.rs`。官網 repo 的範例只依畫面與行為重寫。
- (d) 負責 `examples/demos/src/effects/**`，含 mesh、filters、rendering、misc、three 及所有依賴 M9 的 demo。Web 表單貼圖只在 demo 內實作，沿用 M6b 的 PerspectiveMesh。影片驗證在 `Player::prepare` 逐步定位，桌面用本機預取影格，影片與影格均不編入建置產物。
- 共用播放器由 (d) 先整合 (b)(c) 的頁面控制、主執行緒 OffscreenCanvas 與實際取圖需求，另接入 (a) 的影片與 DOM 支援。範圍為 `examples/demos/Cargo.toml`、`examples/demos/src/{demo,web,desktop}.rs`、`examples/demos/src/player/{mod,input,tests}.rs`、`examples/demos/web/{index.html,page.js}`。保留頁面上的 canvas 供定位，畫布大小依清單。僅為選用實際繪製的 OffscreenCanvas，(d) 可修改 `benchmarks/page/demo.js` 和 `benchmarks/tests/**` 中對應的回歸測試，計時範圍及方法不變。共用修改單獨合併，各組再接入。
- 各組依第 4.2、6 節逐檔查來源和授權。需本機提供的素材、長文、影片及 shader，桌面沿用 `https://reference.invalid/` 的本機掛載，Web 沿用 `/reference/`，缺檔不影響建置。各線提交對照清單，M9 包含上游保留與延後案例，demo 逐格列出結果、替換依賴及需看圖的項目。複核者逐張確認新增基準圖，並依第 4.2 節並排檢查文字與無法量出變化的節點。

### 6.2 公開 repo

- 第一次推送前重建歷史：W0 合併後、W1 開分支前，以當時內容建立沒有父節點的新 `main`，之後的分支都從它開出。舊歷史只留在本機備份，不推送。
- 只推送通過複核並合併的 `main`，不推送工作分支，不強制推送。
- `scripts/prepush-check.sh` 檢查 `git rev-list main` 的全部檔案內容、commit 訊息、作者與提交者，任一項命中就失敗：
  - 非 noreply 信箱（`THIRD_PARTY_NOTICES.md` 與第三方授權檔中的原始版權行除外）、家目錄路徑、常見金鑰格式
  - commit 的作者或提交者信箱與 `git config user.email` 設定的 GitHub noreply 不完全相同
  - 歷史中有超過一個根 commit
  - 圖片、壓縮檔等非文字檔，或內嵌 data URI、長 base64 的文字檔，未以 blob id、檔名與理由登記在 `scripts/prepush-allow.txt`。登記時只能豁免信箱規則，以及非文字檔的個別禁用詞；豁免須附理由，且只對該 blob 的內容有效
  - Spine 匯出檔、超過 1 MB 且不在 `scripts/prepush-allow.txt` 的檔案（每筆附理由，由複核者確認）、圖片中的文字或 EXIF 中繼資料
  - 禁用詞（公司、專案、使用者與機器名稱）；清單放在 git 目錄的 `info/denylist.txt`，不進 repo，缺少清單時視為失敗
- 以本機 pre-push hook 強制執行，並拒絕 `main` 以外的 ref。
- 首次推送前由單一子代理完成 `README.md`、上述腳本與 `THIRD_PARTY_NOTICES.md`，並經獨立複核。
- 不提交 PixiJS 原始碼副本與基準圖，也不提交 Spine 官方範例素材；由 W1 (b) 的 `scripts/fetch-reference.sh` 取得固定版本並放在忽略目錄。
- 自建基準圖與測試字型可以提交，但以 Spine 官方或自有素材產生的圖與參考數值除外。字型須允許再散布並附授權檔；子集化後若原授權有保留字型名稱，須改名。
- 不提交或發布建置好的 WASM 與 JS bundle。日後若要發布，先產生全部依賴的授權清單。

## 7. Spine

已知事實：
- Spine 匯出檔必須由相同 major.minor 的 runtime 讀取。官方 TypeScript runtime 只讀入版本而不比對，所以 `rpixi-spine` 要自己檢查。
- crates.io 上的 Rust 選項：`rusty_spine` 0.8.0（4.2，2024-05 後未更新）；`spine2d` 0.7.1、`spine_runtime` 0.2.4、`chine` 0.2.0（4.3，都很新）。沒有一個能讀 4.0 或 3.8。官方沒有 Rust runtime。

決定（使用者，2026-12-31）：採用 4.3 的現成 crate，不移植舊版 runtime。舊版匯出檔須以 Spine 4.3 Editor 重新匯出才能在 rpixi 使用，不提供相容層；載入時版本不符要回傳明確錯誤。

W1 (c) 的結論：選用 `spine2d` =0.7.1。以官方 4.3 素材比對 1,091 個情境，姿勢與官方 C++ runtime 一致；損壞輸入不 panic；`.skel` 與 JSON 皆可載入。細節在 `crates/rpixi-spine/EVALUATION.md`。
- 以 `=` 鎖定版本，不把第三方原始碼複製進 repo。只透過 `rpixi-spine` 自己的型別對外，讓日後能更換 crate；升級前先重跑 `eval/`。
- 它標示為 MIT／Apache 並自稱獨立重寫，但註解與部分函式顯示參照了官方 runtime，因此一律依 Spine Runtimes License 處理。
- 已知限制：含繪製順序資料夾的 JSON 會被拒絕；`.skel` 正常，建議使用。

授權要求（依 2026-11-14 版 Spine Runtimes License，非法律意見）：
- `rpixi-spine` 保持可選且預設不啟用，不標 MIT，目錄內附 Runtimes License 全文與版權聲明；README 註明任何使用此 crate 的開發者都需自有 Spine Editor 授權。
- 官方範例素材只作本地測試，不提交。自有素材也不得提交。

## 8. 性能比較

要回答三個問題：在瀏覽器裡 rpixi 是否比 PixiJS 快；rpixi 原生版與自己的 Web 版相差多少；哪些情境反而較慢。

對照組（PixiJS 固定 8.24.0）：

| 代號 | 執行方式 |
|---|---|
| P-GPU | PixiJS，Chrome WebGPU |
| P-GL | PixiJS，Chrome WebGL2 |
| R-GPU | rpixi WASM，Chrome WebGPU |
| R-GL | rpixi WASM，Chrome WebGL2 |
| R-N | rpixi 原生，Metal |

主要結論只看 R-GPU 對 P-GPU、R-GL 對 P-GL。R-N 另列，因為平台不同，不得直接當成「比 PixiJS 快」的證據。

場景（固定亂數種子，每項取多個物件數）：

| 場景 | 測什麼 |
|---|---|
| 移動 sprite：1k、10k、50k、100k | 變換更新與批次上傳 |
| 靜態 sprite：同上 | 指令重用 |
| 深層巢狀樹，每幀更新 1% 與 100% 節點 | dirty 傳遞 |
| 多貼圖與多混色交錯 | 批次中斷 |
| Graphics：靜態與每幀重建 | 三角化 |
| mask 與 filter 疊加 | render pass 切換 |
| Text：靜態與每幀變更 | 排版與 glyph atlas |
| BitmapText：靜態與每幀變更 | 預製字型的批次 |
| Mesh（自訂 shader） | 自訂幾何與材質切換 |
| TilingSprite 與 NineSliceSprite | 特化 sprite 管線 |
| ParticleContainer | 大量粒子 |
| 10k 個可互動節點的指標移動 | hit test |
| Spine：多個骨架同時播放，骨架計算與算繪時間分開記錄 | 對照官方 `spine-pixi-v8` 4.3 |

指標：
- CPU 幀時間：Web 四組用同一支 JS harness，官網 demo 在 `demo.frame()` 前後、性能場景在 `step(i)` 前後讀 `performance.now()`；官網 demo 的時鐘、輸入與其他準備先在計時外的 `prepare` 完成。計時的部分同步完成更新與送出，以影格編號推進，不經過 ticker，也不得截圖（桌面播放器平時在 `frame()` 內截圖，計時時須關閉）。R-N 畫到貼圖，不經過 surface 與 present，只與自己比較。這個時間另外量，不與吞吐量取自同一個迴圈，否則會混入等待前幾幀的時間：一次只畫一幀，等 GPU 完成才畫下一幀，等待時執行緒保持忙碌，以免處理器降頻。固定場景至少 200 幀且至少 0.5 秒。它只含主執行緒，報表稱為「main thread」；瀏覽器 GPU 程序的工作（例如 PixiJS 重畫文字的 canvas）只反映在吞吐量。也不以 60 fps 的間隔量，因為處理器會在幀間降頻。單一幀的指令過多時，仍可能等待自己這一幀，報告須註明。固定場景的 Web 四組另列每幀總 CPU：讀 Chrome 回報的程序時間，頁面程序與 GPU 程序分開列，含垃圾回收等背景執行緒，只列數據，不判快慢。這一項在同一次執行的最後另跑一段，至少 200 幀且至少 1 秒，送出前未完成的幀同樣少於 2；等待時不讓執行緒保持忙碌，WebGL2 改以計時器查詢 fence，以免把量測工具的查詢算進去。處理器因此可能降頻，使數值偏高，等待越久偏高越多，所以只用來說明工作落在哪個程序。
- 吞吐量：五組都量，是跨組比較的主要指標。算繪到同尺寸、同格式、同抗鋸齒的 RenderTexture，取自一個不停頓的迴圈；送出前未完成的幀須少於 2。結束時等全部完成，以總時間除以幀數。官網 demo 在 Web 照原樣畫到畫布，R-N 畫到同尺寸的貼圖；`prepare` 與 `settled()` 的時間從總時間扣除。為免 GPU 在扣除的時間裡繼續工作，兩端每步讓出執行緒的次數須相同；需要等待載入或影片定位時，先等已送出的幀完成（計入總時間），再等待。等待由同一支 JS harness 對底層物件執行，PixiJS 與 rpixi 共用：WebGPU 用 `queue.onSubmittedWorkDone()`；WebGL2 用 `fenceSync`，接著呼叫 `gl.flush()`，以 MessageChannel 逐 task 查詢 `getSyncParameter`；R-N 用 `device.poll` 等待指定的 submission。不用 `gl.finish()`（不會真的等待）、`readPixels` 或解除 vsync 的幀間隔（不等 GPU，會高估）。此值不含合成與顯示。正式測量前先校準：片段著色器負載加倍時，GPU 受限場景的時間應約加倍，而 CPU 幀時間的增加量不得超過整幀時間增加量的 5%，以證明沒有混入等待；主執行緒每幀加 2 ms 時，CPU 幀時間、吞吐量的每幀時間與頁面程序的每幀總 CPU 都應增加約 2 ms。
- 60 fps 最大物件數：由吞吐量對物件數內插出每幀 16.7 ms 的點，用各次重複的中位數，且 16.7 ms 須落在兩個實測物件數之間。一般量測的 5 次全部完成後，中位數仍未超過 16.7 ms 的組，才加測更多物件，同樣重複 5 次。仍夾不住時，只寫高於或低於哪個實測物件數。
- GPU 時間：只量 P-GPU、R-GPU、R-N。Web 量這一項時開啟 WebGPU Developer Features，由 harness 包裝 `requestDevice` 加上 `timestamp-query`，再包裝 `beginRenderPass` 注入 timestamp，兩端共用；自我測試確認包裝前後的 features 與 limits 只差這一項。R-N 用 `rpixi-render` 預設關閉的 timestamp。各 pass 的時間重疊時不重複計算。timestamp 要等 GPU 完成後才 resolve。GPU 時間會隨 GPU 頻率與送出的間隔改變，只列數據與 pass 數，不下快慢結論。
- draw call 數：由同一支 harness 攔截底層 draw 呼叫計數。GPU 時間與 draw call 都與 CPU 時間分開跑。
- 記憶體：用 `measureUserAgentSpecificMemory()`，先以已知大小的 ArrayBuffer 與 WASM 記憶體校準；無法涵蓋兩者時改報 renderer process 記憶體。R-N 另列，不跨平台比較。
- 冷啟動：全新 profile，從導覽開始到第一幀送出，含 WASM 編譯。下載大小比較功能相同的建置，並列出 WASM 加 JS glue 的總和。

官網 demo（第 4.2 節的 115 個，逐一比較）：
- 前置：該格已通過畫面比對。未通過者退回修正後再量，不得以「不計」結案。
- 「原樣」負載：內容與參數不變，量 CPU 幀時間與 draw call 數。計時由外層提供同步函式 `demo.frame()`：執行到期的計時器與該步的影格回呼（含 PixiJS Ticker 與 GSAP），並完成全部份數的更新、繪製與送出。時鐘、輸入、資源載入與影片定位先在計時外的 `prepare` 完成；`frame()` 觸發的載入，之後以 `settled()` 等待，也不計時。「不經過 ticker」只適用上方的固定場景。只供檢查用的包裝（例如文字追蹤）在量測時關閉。rpixi 端的範圍相同，「放大」也用同一個函式。
- 「放大」負載：另加量吞吐量，總結以此為準。外層的 `Application` 讓 N 份 demo 共用 renderer 與時鐘，每份有自己的 stage 與相同的 `app.screen`，排格用的變換加在 stage 外層的節點；排成 √N×√N 格，每份縮為 1/√N，總像素大致不變。rpixi 端用相同排法，輸入只送第 1 份。
- N 取 1、4、16、64、256 中第一個讓 P-GL 吞吐量達到每幀 4 ms 的值，五組相同；到 256 仍不足就用 256。PixiJS 任一後端在該級記憶體不足、報錯、頁面當掉，或一次量測（含暖機）超過 3 分鐘，就逐級退回，直到兩個後端都能跑完。N 只依 PixiJS 的結果決定，在量 rpixi 之前寫入 `tests/demos.toml`，之後不改。退回的原因，以及退回後未達 4 ms 者，都在 `benchmarks/DEMOS.md` 註明，不得據此推論 rpixi 較快。rpixi 在選定的 N 記憶體不足、報錯或當掉是缺陷，須修正，不得以此退回；若只是較慢，則量到跑完並照實記錄。
- 不適合複製者（DOM、影片、全螢幕 shader）改為放大畫布，方式記在 `tests/demos.toml`。輸入座標改為相對畫布大小，並自檢放大後輸入仍會改變畫面；畫面由 DOM 顯示者改比整頁截圖。
- 步數固定：第 1–300 步暖機，量第 301–600 步，五組相同，不套用下方的穩定條件。量測的步數依序均分成六段，輪流量吞吐量與 CPU 幀時間，換段前先等已送出的幀完成（計入吞吐量段的時間）。動畫較早結束者另訂區間，五組仍相同；區間不足 300 步者不分段，兩種時間各開一次 Chrome（R-N 各啟動一次），各量整個區間，以免每段太短，開頭與結尾的等待影響結果。
- 重複 3 次，每次開新的 Chrome 與全新 profile（R-N 重新啟動程式），各組交錯。只有「放大」的兩組 Web 對照，在 CPU 時間或吞吐量任一項差距 5%–15% 或範圍重疊時加測 5 次，以這 5 次為準；仍重疊就記為「無明顯差異」。CPU 時間已依下方 0.02 ms 的規則判定者，不因 CPU 時間加測。
- 統計只用「放大」：R-GPU／P-GPU 與 R-GL／P-GL 分開，CPU 時間與吞吐量分開，各列樣本數、各類較快／無明顯差異／較慢的數量與幾何平均。只列差值者仍計入快慢的數量，但不算入幾何平均，並註明有幾個；「接近量測下限」者另計個數。P-GL 在選定的 N 未達 4 ms 的 demo 自成一組：依決定 N 時的結果分組，在量 rpixi 之前定案並寫入 `tests/demos.toml`，兩個後端的對照使用相同分組。這一組以相同方式另列數量與幾何平均，與主要總結並列在同一張表，但不併入；結論須同時說明這一組中 rpixi 較慢的項目。CPU 時間不到吞吐量時間一半者標示「受限於主執行緒以外」（GPU，或瀏覽器的 GPU 程序）；這裡的 CPU 時間用平均，不用中位數。兩種時間取自不同段落，所以這只是提示，不作為判定依據。R-N 只列數據。
- `benchmarks/DEMOS.md`：一個 demo 一列，不省略較慢、`unsupported` 或 `n/a` 的項目，並註明 `adapted` 替換了什麼。
- 以 demo 為單位存檔，可中斷續跑。全部跑完估計 12 到 17 小時，不含固定場景與受干擾的重跑，螢幕須全程開啟，可分兩晚。W6 開始前先試跑，校正每次載入的時間；另選幾個 GPU 受限的 demo，比較分段與連續 300 步的吞吐量，相差超過 3% 時，每段前 10 步不計；各次重複的範圍過大時，量測區間延長到第 900 步。這兩項在正式量測前定案，五組相同；並讓 rpixi 在選定的 N 跑完全部 demo 一次，不記錄時間，當掉或報錯先修正，避免正式量測中途換版。

方法：
- 同一台機器、接電源、沒有其他高負載程式；前景有視窗。畫布大小、DPR、抗鋸齒、貼圖與更新邏輯完全相同。
- 使用固定版本的 Chrome for Testing 與全新 profile，關閉背景與遮蔽視窗節流，螢幕固定 60 Hz。每輪前後記錄系統負載、溫度與螢幕鎖定狀態，並偵測畫面停頓；異常就重跑。
- rpixi 的速度與下載大小必須來自同一份建置；報告列出最佳化等級、LTO、SIMD 與 `wasm-opt` 參數。PixiJS 用官方 production 版。
- 頁面以 COOP／COEP 標頭提供，取得較精細的 `performance.now()`。
- 正式量測前先校準，結果列入報告。未通過的指標與組別不得量測，修正後重新校準；換版或隔夜續跑時也重新校準。記憶體 API 涵蓋不到 WASM 時，依上方改報 renderer process，不算未通過。
- 量時間、記憶體與冷啟動時，每次重複都開新的 Chrome 與全新 profile，R-N 重新啟動程式；draw call 數與畫面比對不計時，可以共用。固定場景暖機至少 5 秒，直到相鄰兩段 60 幀的中位數相差 ≤ 5%，最長 30 秒；再量吞吐量至少 600 幀且至少 2 秒，接著量 CPU 幀時間（幀數見上方），重複 5 次，各組交錯。官網 demo 的暖機、步數與重複次數都照該節，不套用這些數字。
- 單幀指迴圈中相鄰兩幀的間隔，官網 demo 扣除 `prepare` 與 `settled()`；吞吐量與 CPU 幀時間的迴圈都檢查，各用自己的平均。單幀超過 max(100 ms, 平均的 20 倍) 即重跑該次，五組同一規則；連續 3 次都出現時，採用第 3 次的結果。報告逐組列出重跑次數、原因與未採用的值。
- 重複次數不足者不下結論，並列出原因。任一端或 harness 換版後，受影響的場景與 demo 五組全部重新量測；報告的數據都來自同一版。
- 兩端的定時資源回收都關閉，並在報告註明。
- 統計單位是每次重複的代表值（CPU 與 GPU 時間取中位數，吞吐量取平均），報告 5 次的中位數與最小至最大範圍；p95、p99 由各次合併的全部幀計算。範圍重疊或差距小於 5% 時，記為「無明顯差異」；GPU 時間不做這項判定。CPU 幀時間另有兩條，不適用於吞吐量：中位數相差 ≤ 0.02 ms 也記為「無明顯差異」；任一邊 < 0.05 ms 時只列差值，不列倍數。
- 量測下限：每次校準都量只有 1 個 sprite 的場景，結果列入報告。同一後端的兩端共用一個下限，取 PixiJS 與 rpixi 中較小者。這條只用於吞吐量，CPU 幀時間照常比較。兩端都低於該下限的兩倍時，標示「接近量測下限」，不判快慢，但仍列出兩端數值與差值，總結另計個數，並註明其中幾個是 rpixi 的數值較大。只有一端如此時照記快慢，但只列差值，不列倍數，也不算入幾何平均。
- 計時前先擷取一幀比對（只適用上方場景，官網 demo 依第 4.2 節），容許差異像素為 0.6%（等於 128×128 的 100 px），並同時套用第 4 節每通道容差 4 的嚴格守門。BitmapText 使用同一份預製字型，照此比對；Text 使用同一字型檔，改查字串、字級、行數相同，且文字區塊寬高相差 ≤ 5%；測試字串避開連續全形標點，Chrome 會將其縮窄。不符者不計，並列入報告。
- PixiJS 每批貼圖數由裝置上限決定，本機 WebGPU 與 WebGL2 實測皆為 16，與 rpixi 相同；報告記錄每次的實測值。兩邊使用相同的 GPU 偏好設定。

產出與驗收：
- `benchmarks/REPORT.md`：環境、版本、各場景結果、較慢的項目（含只列差值、接近量測下限、P-GL 未達 4 ms，以及每幀總 CPU 較大者）與可能原因、限制。原始數據以 JSON 一併提交，不含機器名稱或使用者名稱。
- 一個指令即可重跑全部測試，demo 可單獨重跑一個、一類或全部。
- 不設必須贏過 PixiJS 的門檻；完成條件是數據完整、可重現。
- 由另一個子代理重測至少 3 個場景與對照組的組合，另隨機抽 10 個 demo，中位數相差 ≤ 10%，且快慢結論相同。
