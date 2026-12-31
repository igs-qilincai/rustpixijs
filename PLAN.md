# rpixi：以 Rust 重寫 PixiJS 的實作計畫

狀態：v12 草案（納入官網 demo），待複核
基準版本：PixiJS 8.24.0（tag `v8.24.0`，MIT）
工具鏈：Rust 1.101.0，targets `aarch64-apple-darwin`、`wasm32-unknown-unknown`
鎖定版本：wgpu 31.0.1、winit 0.30.13（不用 0.31 beta）、accesskit_winit 0.34.3、cosmic-text 0.19.0、earcut 0.4.13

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
7. **向量圖形**：移植 Pixi 自己的路徑建構、線條與 fill 演算法，三角化用 `earcut` crate。不用 lyon。漸層貼圖自行產生，上游是用 Canvas 2D。
8. **文字**：`cosmic-text` 只負責單行塑形與 bidi；斷行、字距、對齊、行高依 Pixi 規則自行實作。預設換行模式與 Pixi 相同，另提供適合中文的 Unicode 模式，中文範例使用後者。自建 glyph atlas，使用中的項目不移動或以版本號通知；繼承 alpha 小於 1 或非 normal 混色，且有描邊、陰影或字形重疊時，改用整塊合成的貼圖；漸層、pattern、模糊陰影與套用 filter 的文字也是。字型一律由資源載入，不內嵌進 WASM，執行時不支援 WOFF2。BitmapText 與完整文字以 Cargo feature 分開。測試使用固定字型檔。
9. **事件**：沿用捕獲／目標／冒泡語意。handler 以 id 登記，取得 `&mut Scene` 與事件，呼叫期間取出再放回。呼叫後若節點已刪除就丟棄；若已被換掉就保留新的；派發途中的新增與移除不得遺失。
10. **Spine**：見第 7 節。
11. **錯誤處理**：library 不因使用者輸入而 panic，回傳 `Result`。

## 4. 里程碑

共同完成條件：
- `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全部通過；可在 Web 使用的 crate 都能以 `wasm32-unknown-unknown` 建置。
- W1 (b) 產出 `tests/visual/scenes.toml`。303 個場景各標：里程碑（以最晚需要的功能為準）、適用後端、基準來源（`upstream`、`self`、`excluded`），後兩者要附理由；`upstream` 若縮小適用後端，除了上游沒有基準圖以外也要附理由。不得有未標記者。各里程碑只驗收標給自己的場景。
  - `upstream`：在適用後端執行並比對。Metal 離屏與 Chrome WebGPU 對 `-webgpu.png`，Chrome WebGL2 對 `-webgl2.png`；上游沒有該後端基準圖者不列入該後端。上游某後端的基準圖有誤時，可逐後端改指定另一張並附理由。除了上游的 pixelmatch 門檻，另加嚴格守門：每通道容差 16，超出的像素數不得高於該場景的門檻；例外逐筆附理由。門檻以真正的 PixiJS 輸出校準，不只用兩張上游圖互比；只能依 PixiJS 的輸出調整，不能依 rpixi 的輸出。
  - `self`：依賴瀏覽器字型的場景。使用固定字型的自建基準圖，三個後端都要跑；首次建立的基準圖由複核者看圖確認。
  - `excluded`：只限需要 compute 或 storage 的場景，只測 Pixi 內部快取、在 rpixi 沒有對應物的場景，依賴瀏覽器或原生 API、在該後端沒有對應物的場景，以及只測 rpixi 不公開的底層編碼 API 的場景。名單由主 session 核可。
- 重量一次 WASM 體積並記錄；含 WebGL2 的版本 gzip 後超過 3 MB 時停下來回報。
- 不得放寬門檻來過關。未通過的場景逐一列出原因與證據，由主 session 決定是否接受。

| 階段 | 內容 | 額外完成條件 |
|---|---|---|
| M0 驗證 | workspace、sprite spike、比對工具、WASM 體積量測 | 三後端畫面一致；報告 WebGPU-only 與含 WebGL2 的 gzip 後體積，後者超過 3 MB 時停下來回報 |
| M1 核心 | 場景圖、變換、bounds、RenderGroup、InstructionSet、RenderLayer、batcher、貼圖、RenderTexture、最小圖片載入、基本混色、Sprite | 指令重用測試 |
| M2 Graphics | 路徑、fill、stroke、漸層、pattern、SVG path、GraphicsContext、graphics-smooth | — |
| M3 特效 | scissor／stencil／alpha／color mask、filter 管線、內建 filter 與自訂 WGSL filter、進階混色、cacheAsTexture | — |
| M4 文字 | Text、BitmapText、SplitText、SDF | 列出 text-bitmap 中使用預製字型、可比對上游的場景；其餘自建基準圖；中英文換行測試 |
| M5 應用層 | Application、ticker、事件、資源載入、spritesheet、AnimatedSprite、壓縮貼圖 | 桌面與 Web 都能玩的小遊戲範例；事件語意測試 |
| M6 其餘物件 | Mesh、Rope、Plane、PerspectiveMesh、TilingSprite、NineSliceSprite、ParticleContainer、culling、自訂 Shader／UniformGroup／Geometry／State、MRT、3D／array／cube 貼圖、prepare、GC、math-extras、SVG 匯出 | — |
| M7 收尾 | 效能調校、API 文件、範例 | 調校前後的數據與改動說明；全部里程碑的場景與測試重跑通過 |
| M8 Spine | skeleton、atlas、動畫、skin、mesh attachment、clipping、混色、雙色染色、slot 物件（在指定 slot 插入節點）、動畫事件、hit test | 骨架姿勢與頂點對照官方 runtime 的輸出；桌面與 Web 播放正確 |
| M9 延伸 | GIF、HTMLText、DOM 疊層、accessibility、VideoSource | 第 1 節表格 |
| MD 官網 demo | 第 4.2 節 | `tests/demos.toml` 的 111 個 demo 都有結論：`full` 與 `adapted` 在適用後端全部通過，`n/a` 經使用者同意 |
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
| 進階混色（21 種） | M3 | 每種都測：固定的前景與背景色組（含半透明）下，GPU 輸出與 CPU 依同一公式算出的值，每通道差 ≤ 2 |
| DisplacementFilter | M3 | 以已知位移圖驗證像素位移的方向與距離，並有自建基準圖 |
| Text、SplitText | M4 | 以上游 text 與 text-split 的 140 個場景為功能清單，每項功能至少一張自建基準圖；未涵蓋者逐一列出理由 |
| 事件與 hit test（56） | M5 | 桌面由 winit 事件轉換層注入，Web 由 Chrome 自動化送出真實指標事件。比對事件型別、target、currentTarget、階段、全域座標（誤差 ≤ 1 px）、button、buttons、detail；連續的 move 先合併；時間戳與 pointerId 不比對 |
| ticker（30） | M5 | 可注入時鐘；測試不依賴實際時間 |
| 資源與 spritesheet（149） | M5 | 桌面讀檔、Web 用 fetch，各測成功、來源不存在（桌面為檔案不存在，Web 為 404）與損壞檔；失敗回傳錯誤而不 panic |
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

範圍以 2026-12-31 的官網 8.x 範例頁為準，共 111 個：
- PixiJS repo 8.24.0 的 `examples/`：103 個（MIT）。
- 官網 repo（pixijs/pixijs.com，commit 4379ea2）的 `blog/examples/`：8 個。該 repo 沒有授權聲明。
- 其中 3 個在官網上隱藏（`html-source_interactive_form`、`graphics_svg-export`、`sprite_mask-channel`），一併納入。
- 不含 3D 範例，那是另一個產品 `@pixi/3d`。

清單 `tests/demos.toml`：每個 demo 標示所需功能與對應里程碑、適用後端、使用的第三方套件、驗證方式、截圖時間點、輸入腳本、性能放大方式與狀態。所需功能若不在任何里程碑內，由主 session 補進計畫。狀態只有三種：
- `full`：內容與行為相同。
- `adapted`：依賴 rpixi 沒有的東西，改用等價做法，並寫明差異。預計包含：Canvas 2D renderer（改以 rpixi 現有後端畫同一畫面）、與 three.js 共用 context、GSAP（以相同的 easing 與時間軸公式自行實作，不移植其原始碼）、`pixi-filters` 的 DropShadowFilter（MIT，以自訂 filter 移植）。
- `n/a`：確實無法在該平台執行。每一筆都要說明理由並經使用者同意，不得自行略過。

rpixi 端放在 `examples/demos/**`，每個 demo 一個模組，同一份程式碼在桌面與 Web 執行。PixiJS 端執行上游原始檔，只在外層注入可控的時間、亂數與輸入，以及固定字型，不改 demo 內容；確需修改者逐筆列出。`offscreen-canvas` 在主執行緒使用 OffscreenCanvas，要支援；在 Worker 執行仍不做。

驗證：
- 決定性執行：時間以每步 1/60 秒推進；亂數用同一個種子與演算法，兩端呼叫順序相同；指標與鍵盤輸入由腳本送出；GSAP、影片、GIF 與物理模擬都跟著同一個時鐘。
- 截圖至少三個時間點：載入完成、動畫中、結束或循環後；有互動者在每個互動步驟後各截一張。
- P-GPU 對 R-GPU、P-GL 對 R-GL 用第 4 節的嚴格守門比對，R-N 對 P-GPU。含動態文字的區域用第 8 節 Text 的規則，文字以外的區域照常比對。
- PixiJS 端每次由上游原始碼即時產生，不提交截圖。
- 另提供本機檢視頁，選一個 demo 即可並排播放兩端，供人工檢查。

公開 repo 的限制：上游素材的來源授權不一，不提交，由腳本從上游取得。`mesh_shader-toy` 的 shader 取自 Shadertoy，授權可能與本 repo 不相容；移植前先查明，不相容者只在本機執行，不提交。其餘 demo 逐檔查來源，規則同第 6 節。

性能：見第 8 節「官網 demo」。

## 5. 風險

| 風險 | 對策 |
|---|---|
| WASM 體積過大 | W1 實測只含 sprite 的 spike，gzip 後含 JS：WebGPU 加 WebGL2 約 0.82 MB，WebGPU-only 約 0.13 MB；完整文字功能約再加 0.5 MB。依第 4 節每個里程碑重量 |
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
- 預設照上游行為。確定是上游錯誤且修正不影響畫面基準時，可由主 session 核可後修正，並記錄在 `docs/DEVIATIONS.md`。已核可：(1) `getFastGlobalBounds` 對巢狀 render group 重複套用變換；(2) 擷取畫面時三個後端一律回傳未預乘的 RGBA（上游 WebGL 的 `getPixels` 不做反預乘），來源本來就未預乘的貼圖不再除一次。(2) 由 W2 (b) 實作時補入該文件。(3) `onRender` 階段才首次掛上的回呼，一律從下一幀開始執行；(4) 派發途中被移除的 listener 不再執行，執行中的 handler 與 `onRender` 不會被遞迴呼叫。(3)、(4) 不是上游錯誤，而是上游行為不一致或與 DOM 不同，經個別核可。

已知要處理的間接來源：

| 上游檔案 | 來源 | 處理 |
|---|---|---|
| `Polygon.contains`（W0 已移植） | `point-in-polygon`，MIT | 補聲明 |
| `buildAdaptiveBezier`、`buildAdaptiveQuadratic` | mattdesl 套件（npm 標示 BSD-3-Clause）、antigrain 2.4 | 加聲明 |
| `buildArcTo` | fxcanvas，授權未查到 | 重寫 |
| `roundShape` | Stack Overflow，CC BY-SA | 重寫 |
| `ColorMatrixFilter`、`NoiseFilter` | glfx.js；前者另有 Stack Overflow | 前者的 hue 重寫，其餘加聲明 |
| DDS 解析、mipmap 與 Basis／KTX2 worker | DirectXTex、web-texture-tool | 查明後加聲明 |

### 6.1 平行實作

規則：
- 每條工作線只改自己的檔案範圍。需要改共用介面時停下來回報，由主 session 協調。
- 多個 crate 共用的依賴版本在 W0 定於根 `Cargo.toml`；只有單一 crate 用到的，以 `=` 版本寫在該 crate 自己的 `Cargo.toml`。新增依賴要在回報中列出。`Cargo.lock` 衝突以 rebase 後重新產生解決。
- 每條負責驗收的工作線，另擁有 `tests/visual/scenes/<里程碑>/**`。各里程碑的模組由 W1 (b) 預先建立並宣告，之後不改共用登記檔；`scenes.toml` 與 `upstream-tests.toml` 的修改由主 session 核可。M6 在 `scenes.toml` 與場景目錄中分成 `M6a`、`M6b`，各歸一條工作線；兩者都通過才算 M6 完成。
- 同時進行的實作工作線以 4 條為上限。
- 合併逐條進行：複核通過、rebase 到最新 `main`、重跑完整檢查後才合併。

| 波次 | 工作線與檔案範圍 | 前置 |
|---|---|---|
| W0 | 單一子代理：workspace、鎖定版本、各模組空檔與 `lib.rs` 宣告；math、color、bounds、shapes 完整實作 | 計畫通過 |
| W1 | (a) 三後端 spike：`rpixi-render/**`、`examples/spike/**`；(b) 比對工具、瀏覽器執行器、`scenes.toml`、`upstream-tests.toml`：`tests/visual/**`、`tests/upstream-tests.toml`、`scripts/fetch-reference.sh`；(c) Spine 可行性：`rpixi-spine/**`；(d) 文字可行性：`rpixi-text/**` | W0 |
| W1.5 | (a) 整合與 M0 驗收：以 W1 (a) 現有的公開 API 實作比對工具的 `Engine`，場景定義於 M0 模組；處理合一 skrifa 版本、文字 feature、共用的 `wasm-bindgen-test`、把自我測試納入 `scripts/check.sh`。範圍：`tests/visual/**`、根 `Cargo.toml`、`Cargo.lock`、`scripts/check.sh`、各 crate 的 `Cargo.toml`、`rpixi-text/src/**`。(b) 凍結介面：`rpixi-core/src/{interface,scene,hit_test,graphics}/**`、`rpixi-render/src/{stats,registry}.rs`、`rpixi/src/events/**`，以及 core、render、facade 的 `lib.rs`；不改 W1 (a) 既有函式的簽名，所以 (a) 不必等 (b) | W1 全部 |
| W2 | (a) `rpixi-core/src/{scene,hit_test}/**`；(b) `rpixi-render/**`，含共用的 shader 資源綁定 `rpixi-render/src/shader/**`，並實作 `RenderStats` 與資源登記表、偵測 context 遺失，且能由貼圖庫的來源資料重建；(c) `rpixi-core/src/graphics/**`；(d) `rpixi/src/assets/**` | W1.5 |
| W2-D | demo 盤點與工具，與 W2 平行、不占實作工作線：`tests/demos.toml`、`tests/demos/**`、`scripts/fetch-reference.sh`。完成 111 個 demo 的清單、PixiJS 端的決定性執行與截圖、並排檢視頁；並預先建立 `examples/demos/**` 的骨架與各 demo 的空模組 | 計畫 v12 通過 |
| W2.5 | 單一子代理：M1 整合與驗收，並記錄 sprite 場景的初步幀時間，供日後發現效能退步；另移植至少 3 個 demo 並通過驗證 | W2 |
| W3 | (a) M2：`rpixi-render/src/graphics/**`、`rpixi-core/src/graphics/**`；(b) filter、混色、cacheAsTexture：`rpixi-render/src/{filter,render_group}/**`；(c) 排版與字型解析：`rpixi-text/**`；(d) 事件、Application、ticker：`rpixi/src/{events,app}/**`、`rpixi-core/src/hit_test/**` | W2.5 |
| W3.5 | (a) mask 與 M3 驗收：`rpixi-render/src/{mask,filter,render_group}/**`；(b) 文字渲染與 M4 驗收：`rpixi-render/src/text/**`、`rpixi-text/**`；(c) 性能測試工具：`benchmarks/**`（可改根 `Cargo.toml` 的成員與 `scripts/check.sh`）；完成 harness，以及 sprite、巢狀樹、混色、Graphics、filter、hit test 場景的兩端實作，並預先建立其餘場景的目錄 | W3 |
| W4 | (a) M6a 物件與工具：TilingSprite、NineSliceSprite、ParticleContainer、culling、prepare、GC、math-extras、SVG 匯出；(b) M6b Mesh 與材質：Mesh、Rope、Plane、PerspectiveMesh、自訂 Shader 的公開 API、MRT、3D／array／cube 貼圖；(c) M8；(d) M5 其餘與 M5 驗收：AnimatedSprite、壓縮貼圖、小遊戲。各線在 `benchmarks/scenes/<名稱>/**` 補上兩端場景：(a) ParticleContainer、TilingSprite、NineSliceSprite；(b) Mesh；(c) Spine；(d) mask、Text、BitmapText | W3.5 |
| W4.5 | (a) M9：GIF、HTMLText、DOM 疊層、accessibility、VideoSource；(b)(c)(d) 官網 demo 三線，依 `tests/demos.toml` 的分組各做約三分之一：`examples/demos/<分組>/**`。發現引擎缺陷時回報，由主 session 指派修正。依賴 M9 的 demo 排在 (a) 合併之後 | W4 |
| W5 | MD 驗收（全部 demo 重跑一次），接著 M7 | W4.5 |
| W6 | M10：由未參與調校的子代理單獨執行，期間不得有其他工作線在跑 | W5 |

PixiJS 端的性能場景依官方效能指南撰寫，由複核者確認沒有刻意寫慢。W3.5 與 W4 的驗收線各移植至少 3 個所屬里程碑的 demo，以便提早發現功能缺口。W5 的調校開始前凍結場景、demo 與 PixiJS 端，之後的修改由主 session 核可。

W1.5 凍結的介面：`NodeId`／`NodeKind`／`View`、InstructionSet 與元素型別、pipe 登記方式、`TextureId`／TextureSource／frame、BlendMode、Effect（mask 與 filter）描述、可自訂頂點格式的 batcher、事件與 onRender 簽名、離屏擷取函式（非同步，帶逾時與遺失錯誤）、renderer 的 destroy、實際後端與 adapter 的回報、貼圖的局部更新與 alpha 模式、錯誤型別、Shader／UniformGroup／Geometry／State 的描述型別（filter、Graphics、Mesh 共用）、`RenderStats`（本幀元素數、draw call、貼圖上傳、緩衝上傳、三角化與 glyph 光柵化次數，以及存活的貼圖與緩衝數）、GPU 資源登記表（建立、觸碰、釋放、最後使用時間，時鐘可注入）；`View` 的執行順序與 `ctx`、元素鍵、區段指令、共用資源表與版本號、節點移除通知；貼圖庫（core 持有 `TextureId` 與 CPU 端來源資料，負責建立、局部更新與銷毀，render 依 id 延遲上傳）；`FillStyle`／`StrokeStyle`（Graphics 與 Text 共用）。

所有 render 模組都經由登記表建立 GPU 資源；W4 (a) 只加回收策略與公開 API。不能依賴 wgpu 的內部計數，WebGPU 後端固定回傳預設值。

凍結分兩級。W2 會用到的型別必須有可編譯的定義與契約測試。事件簽名，以及 filter、Shader、UniformGroup、Geometry、State 的描述先定簽名，W3 開工前可依 W2 的結果修正一次，由 W2.5 執行。

共用型別集中在 `rpixi-core/src/interface/**`，W2 各線只能使用，不得修改。W1.5 (b) 另提供記錄指令的假 renderer 與手工建立 InstructionSet 的工具：W2 的 (a)、(c) 用前者測試，(b) 用後者測試，(d) 直接對貼圖庫測試。這些工具放在 `rpixi-core/src/interface/**`，不另設 Cargo feature。比對工具的 `Engine` 改接正式場景圖，由 W2.5 完成。

W1.5 (b) 的完成條件：
- 逐項對照 `rpixi-spine/EVALUATION.md` 與 `rpixi-text/EVALUATION.md` 列出的介面需求，標明由哪個介面滿足，或不採用的理由。
- 以兩個假 view 做契約測試：一個輸出多個帶鍵元素、插入子節點並使用遮罩區段；另一個依共用資源的版本重新排版。
- 桌面測試通過，並能建置 wasm32。

Spine 相關介面依 `rpixi-spine/EVALUATION.md` 的需求凍結。

W4 與 W4.5 開工前，由主 session 依當時的程式碼補上各工作線的檔案範圍。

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
- CPU 幀時間：Web 四組用同一支 JS harness，在 `step(i)` 前後讀 `performance.now()`。`step` 同步完成更新與送出，以影格編號推進，不經過 ticker。R-N 扣除取得 surface 貼圖與 present 的時間，只與自己比較。
- 吞吐量：五組都量，是跨組比較的主要指標。算繪到同尺寸、同格式、同抗鋸齒的 RenderTexture，最多保留 2 幀未完成，結束時等全部完成，以總時間除以幀數。等待由同一支 JS harness 對底層物件執行，PixiJS 與 rpixi 共用：WebGPU 用 `queue.onSubmittedWorkDone()`；WebGL2 用 `fenceSync`，接著呼叫 `gl.flush()`，以 MessageChannel 逐 task 查詢 `getSyncParameter`；R-N 用 `device.poll` 等待指定的 submission。不用 `gl.finish()`（不會真的等待）、`readPixels` 或解除 vsync 的幀間隔（不等 GPU，會高估）。此值不含合成與顯示。正式測量前先校準：片段著色器負載加倍時，GPU 受限場景的時間應約加倍。
- 60 fps 最大物件數：由吞吐量對物件數內插出每幀 16.7 ms 的點。
- GPU 時間：只量 P-GPU、R-GPU、R-N，並開啟 WebGPU Developer Features。Web 由 harness 包裝 `beginRenderPass` 注入 timestamp，兩邊共用；PixiJS 以 `gpu` 選項傳入已啟用該 feature 的 device，並照抄上游的 `requiredFeatures` 與 `requiredLimits`、一併傳入 adapter。timestamp 要等 GPU 完成後才 resolve。
- draw call 數：由同一支 harness 攔截底層 draw 呼叫計數。GPU 時間與 draw call 都與 CPU 時間分開跑。
- 記憶體：用 `measureUserAgentSpecificMemory()`，先以已知大小的 ArrayBuffer 與 WASM 記憶體校準；無法涵蓋兩者時改報 renderer process 記憶體。R-N 另列，不跨平台比較。
- 冷啟動：全新 profile，從導覽開始到第一幀送出，含 WASM 編譯。下載大小比較功能相同的建置，並列出 WASM 加 JS glue 的總和。

官網 demo（第 4.2 節的 111 個，`n/a` 除外，全部逐一比較）：
- 五組都量。指標為 CPU 幀時間、吞吐量與 draw call 數；只能在 Web 執行者量四組。
- 每個 demo 量兩種負載。「原樣」：官網的內容與參數不變。「放大」：把整個 demo 的內容複製 N 份放進同一場景，N 取 1、4、16、64、256 中第一個讓 P-GPU 或 P-GL 每幀達到 4 ms 的值，五組用同一個 N。多數 demo 原樣負載很輕，差距會落在量測誤差內，要靠放大才看得出來；兩種結果都要列。不適合複製者（全螢幕效果等）改為放大畫布或物件數，方式記在 `tests/demos.toml`。
- 計時用與驗證相同的決定性執行，互動由腳本持續輸入。計時前先通過第 4.2 節的畫面比對，不符者不計，並列入報告。
- 暖機至少 2 秒並達到下方的穩定條件，再量 300 幀，重複 3 次，各組交錯。兩端差距在 5% 到 15% 之間，或範圍重疊的 demo，改用下方完整的重複次數重測。
- `adapted` 的 demo 另外標示，不計入總結的快慢統計。
- 報告 `benchmarks/DEMOS.md`：一個 demo 一列，不得省略較慢或失敗的項目；另依類別彙整較快、無明顯差異、較慢的數量，以及耗時比的幾何平均。

方法：
- 同一台機器、接電源、沒有其他高負載程式；前景有視窗。畫布大小、DPR、抗鋸齒、貼圖與更新邏輯完全相同。
- 使用固定版本的 Chrome for Testing 與全新 profile，關閉背景與遮蔽視窗節流，螢幕固定 60 Hz。每輪前後記錄系統負載、溫度與螢幕鎖定狀態，並偵測畫面停頓；異常就重跑。
- rpixi 的速度與下載大小必須來自同一份建置；報告列出最佳化等級、LTO、SIMD 與 `wasm-opt` 參數。PixiJS 用官方 production 版。
- 頁面以 COOP／COEP 標頭提供，取得較精細的 `performance.now()`。
- 每次重複都重新載入頁面。暖機至少 5 秒，直到相鄰兩段 60 幀的中位數相差 ≤ 5%，最長 30 秒；再量 600 幀，重複 5 次，各組交錯。
- 統計單位是每次重複的代表值（CPU 與 GPU 時間取中位數，吞吐量取平均），報告 5 次的中位數與最小至最大範圍；p95、p99 由合併的 3,000 幀計算。範圍重疊或差距小於 5% 時，記為「無明顯差異」。
- 計時前先擷取一幀比對，容許差異像素為 0.6%（等於 128×128 的 100 px），並同時套用第 4 節每通道容差 16 的嚴格守門。BitmapText 使用同一份預製字型，照此比對；Text 使用同一字型檔，改查字串、字級、行數相同，且文字區塊寬高相差 ≤ 5%；測試字串避開連續全形標點，Chrome 會將其縮窄。不符者不計，並列入報告。
- PixiJS 每批貼圖數由裝置上限決定，本機 WebGPU 與 WebGL2 實測皆為 16，與 rpixi 相同；報告記錄每次的實測值。兩邊使用相同的 GPU 偏好設定。

產出與驗收：
- `benchmarks/REPORT.md`：環境、版本、各場景結果、較慢的項目與可能原因、限制。原始數據以 JSON 一併提交，不含機器名稱或使用者名稱。
- 一個指令即可重跑全部測試，demo 可單獨重跑一個、一類或全部。
- 不設必須贏過 PixiJS 的門檻；完成條件是數據完整、可重現。
- 由另一個子代理重測至少 3 個場景與對照組的組合，另隨機抽 10 個 demo，中位數相差 ≤ 10%，且快慢結論相同。
