//! Bounded BasisLZ symbol streams for 2D, non-video ETC1S images.
//! Layout and predictor rules follow the BasisLZ appendix of the KTX 2.0 specification.

use basisu::basislz::{
    amf::ApproxMoveToFront,
    decoder::BitwiseDecoder,
    etc1s::{Endpoint, Selector},
    huffman::HuffmanDecodingTable as Model,
};
use basisu::color::Color32;

pub(super) struct Tables {
    endpoints: Vec<Endpoint>,
    selectors: Vec<Selector>,
    predictions: Model,
    deltas: Model,
    choices: Model,
    runs: Model,
    history: usize,
}

pub(super) fn padded(bytes: &[u8]) -> Vec<u8> {
    // The decoder can look ahead up to 23 bits even after running out of input.
    // Reserve 32 more bits, and check after each code that none were consumed.
    [bytes, &[0u8; 4]].concat()
}

struct Bits<'a>(BitwiseDecoder<'a>);

impl Bits<'_> {
    // The 14-bit alphabet size bounds the number of symbols. Check the
    // prefix code before building any lookup table. There can be at most
    // 16,383 leaves, so even the deepest tree fits its signed 16-bit links.
    fn table(lengths: &[u8]) -> Option<Model> {
        let mut space = 65536usize;
        let mut symbols = 0;
        for &length in lengths {
            if length > 0 {
                space = space.checked_sub(65536 >> length)?;
                symbols += 1;
            }
        }
        if space != 0 && symbols != 1 {
            return None;
        }
        let mut table = Model::new();
        table.init(lengths.len(), lengths).then_some(table)
    }

    fn model(&mut self, limit: usize) -> Option<Model> {
        const ORDER: [usize; 21] = [
            17, 18, 19, 20, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15, 16,
        ];
        let n = self.0.get_bits(14) as usize;
        if n > limit || self.0.bits_remaining() < 32 {
            return None;
        }
        // An unused alphabet (e.g. selector repeats) can be empty.
        if n == 0 {
            return Some(Model::new());
        }
        let mut codes = [0; 21];
        for &index in ORDER.get(..self.0.get_bits(5) as usize)? {
            codes[index] = self.0.get_bits(3) as u8;
        }
        let decoder = Self::table(&codes)?;
        let mut lengths = Vec::with_capacity(n);
        while lengths.len() < n {
            let tag = self.symbol(&decoder)?;
            // Codes 17 and 18 repeat zero. 19 and 20 repeat the
            // preceding non-zero code length.
            let (length, run) = if tag < 17 {
                (tag as u8, 1)
            } else {
                let (base, bits) = [(3, 3), (11, 7), (3, 2), (7, 7)][tag - 17];
                let length = if tag < 19 {
                    0
                } else {
                    *lengths.last().filter(|&&v| v != 0)?
                };
                (length, base + self.0.get_bits(bits) as usize)
            };
            if run > n - lengths.len() || self.0.bits_remaining() < 32 {
                return None;
            }
            lengths.resize(lengths.len() + run, length);
        }
        Self::table(&lengths)
    }

    fn symbol(&mut self, model: &Model) -> Option<usize> {
        if !model.is_valid() {
            return None;
        }
        let before = self.0.bits_remaining();
        let index = self.0.decode_huffman(model) as usize;
        let size = *model.code_sizes.get(index)? as usize;
        let after = self.0.bits_remaining();
        (after >= 32 && size != 0 && before == after + size).then_some(index)
    }

    fn done(&self) -> bool {
        (32..40).contains(&self.0.bits_remaining())
    }

    // Both variable-length codes represent biased run counts. Stop at
    // the available budget instead of ever accumulating an unbounded sum.
    fn run(&mut self, bits: u32, max: usize) -> Option<usize> {
        let mut value = 0u64;
        for shift in (0..32).step_by(bits as usize) {
            value += u64::from(self.0.get_bits(bits)) << shift;
            if value > max as u64 {
                return None;
            }
            if self.0.get_bits(1) == 0 {
                return (self.0.bits_remaining() >= 32).then_some(value as usize);
            }
        }
        None
    }
}

fn endpoints(count: usize, stream: &[u8]) -> Option<Vec<Endpoint>> {
    let bytes = padded(stream);
    let mut bits = Bits(BitwiseDecoder::new(&bytes));
    let colors = [bits.model(32)?, bits.model(32)?, bits.model(32)?];
    let intensity = bits.model(8)?;
    let mono = bits.0.get_bits(1) == 1;
    let mut channels = [16u8; 3];
    let mut inten5 = 0;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        inten5 = (inten5 + bits.symbol(&intensity)? as u8) & 7;
        for component in &mut channels[..if mono { 1 } else { 3 }] {
            let band = match *component {
                0..=9 => 0,
                10..=21 => 1,
                _ => 2,
            };
            *component = (*component + bits.symbol(&colors[band])? as u8) & 31;
        }
        let [r, g, b] = if mono { [channels[0]; 3] } else { channels };
        values.push(Endpoint {
            color5: Color32::new(r.into(), g.into(), b.into(), 0),
            inten5,
        });
    }
    bits.done().then_some(values)
}

fn selectors(count: usize, stream: &[u8]) -> Option<Vec<Selector>> {
    let bytes = padded(stream);
    let mut bits = Bits(BitwiseDecoder::new(&bytes));
    // Global and hybrid selector codebooks are out of scope.
    if bits.0.get_bits(2) != 0 {
        return None;
    }
    let raw = bits.0.get_bits(1) == 1;
    let delta = if raw { None } else { Some(bits.model(256)?) };
    let mut previous = [0u8; 4];
    let mut values = Vec::with_capacity(count);
    for index in 0..count {
        let mut entry = Selector::default();
        for (y, b) in previous.iter_mut().enumerate() {
            if let Some(ref model) = delta
                && index != 0
            {
                *b ^= bits.symbol(model)? as u8;
            } else {
                *b = bits.0.get_bits(8) as u8;
            }
            if bits.0.bits_remaining() < 32 {
                return None;
            }
            for x in 0..4 {
                entry.set_selector(x, y as u32, u32::from((*b >> (2 * x)) & 3));
            }
        }
        entry.init_flags();
        values.push(entry);
    }
    bits.done().then_some(values)
}

impl Tables {
    pub(super) fn read(
        n: usize,
        colors: &[u8],
        m: usize,
        indices: &[u8],
        models: &[u8],
    ) -> Option<Self> {
        if !(1..=16384).contains(&n)
            || !(1..=16384).contains(&m)
            || [colors, indices, models]
                .into_iter()
                .any(|bytes| bytes.is_empty() || bytes.len() > 256 << 10)
        {
            return None;
        }
        let bytes = padded(models);
        let mut bits = Bits(BitwiseDecoder::new(&bytes));
        let predictions = bits.model(257)?;
        let deltas = bits.model(n)?;
        let choices = bits.model(16384)?;
        let runs = bits.model(64)?;
        let history = bits.0.get_bits(13) as usize;
        if !bits.done() || history == 0 || choices.code_sizes.len() > m + history + 1 {
            return None;
        }
        Some(Self {
            endpoints: endpoints(n, colors)?,
            selectors: selectors(m, indices)?,
            predictions,
            deltas,
            choices,
            runs,
            history,
        })
    }
}

pub(super) struct Slice<'a> {
    bits: Bits<'a>,
    history: ApproxMoveToFront,
    selector_run: usize,
    directions: Vec<u8>,
    pattern: u8,
    repeats: usize,
    above: Vec<usize>,
    previous: usize,
    diagonal: usize,
}

impl<'a> Slice<'a> {
    pub(super) fn new(data: &'a [u8], tables: &Tables, columns: usize) -> Self {
        Self {
            bits: Bits(BitwiseDecoder::new(data)),
            history: ApproxMoveToFront::new(tables.history),
            selector_run: 0,
            directions: vec![0; columns.div_ceil(2)],
            pattern: 0,
            repeats: 0,
            above: vec![0; columns],
            previous: 0,
            diagonal: 0,
        }
    }

    pub(super) fn done(&self) -> bool {
        self.bits.done() && self.selector_run == 0 && self.repeats == 0
    }

    fn selector(&mut self, t: &Tables, left: usize) -> Option<usize> {
        let n = t.selectors.len();
        if self.selector_run > 0 {
            self.selector_run -= 1;
            return Some(self.history.get(0) as usize);
        }
        let index = self.bits.symbol(&t.choices)?;
        if index < n {
            self.history.add(index as i32);
            return Some(index);
        }
        let mut slot = index - n;
        if slot == t.history {
            let tag = self.bits.symbol(&t.runs)?;
            let space = left.checked_sub(3)?;
            let run = if tag == 63 {
                self.bits.run(7, space)?
            } else {
                tag
            };
            if run > space {
                return None;
            }
            self.selector_run = run + 2;
            slot = 0;
        }
        if slot >= t.history {
            return None;
        }
        let result = self.history.get(slot) as usize;
        self.history.use_index(slot);
        Some(result)
    }

    // One prediction byte contains four 2-bit directions for a tile
    // of 2x2 blocks. Keep only the current and previous row of state.
    pub(super) fn next<'t>(
        &mut self,
        t: &'t Tables,
        i: usize,
        count: usize,
    ) -> Option<(&'t Endpoint, &'t Selector)> {
        let columns = self.above.len();
        let (x, y) = (i % columns, i / columns);
        let tile = x / 2;
        if (x | y) & 1 == 0 {
            if self.repeats != 0 {
                self.repeats -= 1;
            } else {
                match self.bits.symbol(&t.predictions)? {
                    256 => {
                        let tiles =
                            (count / columns - y).div_ceil(2) * self.directions.len() - tile;
                        let n = self.bits.run(4, tiles.checked_sub(3)?)?;
                        self.repeats = n + 2;
                    }
                    byte => self.pattern = byte as u8,
                }
            }
            self.directions[tile] = self.pattern;
        }
        let shift = (y % 2) * 4 + (x % 2) * 2;
        let point = match (self.directions[tile] >> shift) & 3 {
            0 if x != 0 => self.previous,
            1 if y != 0 => self.above[x],
            2 if x != 0 && y != 0 => self.diagonal,
            3 => (self.previous + self.bits.symbol(&t.deltas)?) % t.endpoints.len(),
            _ => return None,
        };
        self.diagonal = std::mem::replace(&mut self.above[x], point);
        self.previous = point;
        let sel = self.selector(t, count - i)?;
        Some((t.endpoints.get(point)?, t.selectors.get(sel)?))
    }
}
