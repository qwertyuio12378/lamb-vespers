//! 内容校验：CRC32（IEEE 802.3，多项式 0xEDB88320，反射算法）
//!
//! 引擎级校验和：存档信封（LVEngine.storage）用它检测存档是否被截断 / 篡改 / 写坏；
//! 支持分段累计（begin / update / finish），便于宿主按块喂数据。
//! 进位无关：对任意 UTF-8 字节串结果恒定，可跨 wasm / JNI 两套载体互相校验。

/// 运行时生成的 256 项查表（const fn，编译期求值）
const fn make_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}
static TABLE: [u32; 256] = make_table();

/// 一次算完
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in bytes {
        c = TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// 8 位十六进制小写
pub fn hex8(v: u32) -> String {
    format!("{:08x}", v)
}

/// 分段累计器（大字符串按块喂入）
#[derive(Clone, Copy, Debug)]
pub struct Crc32Acc {
    state: u32,
    bytes: u64,
}

impl Default for Crc32Acc {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32Acc {
    pub fn new() -> Self {
        Crc32Acc { state: 0xFFFF_FFFF, bytes: 0 }
    }
    pub fn begin(&mut self) {
        self.state = 0xFFFF_FFFF;
        self.bytes = 0;
    }
    pub fn update(&mut self, bytes: &[u8]) {
        let mut c = self.state;
        for &b in bytes {
            c = TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
        }
        self.state = c;
        self.bytes += bytes.len() as u64;
    }
    /// 结束并返回结果（不改变内部状态，可重复读）
    pub fn finish(&self) -> u32 {
        !self.state
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_vectors() {
        assert_eq!(crc32(b""), 0x0000_0000);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b"The quick brown fox jumps over the lazy dog"), 0x414F_A339);
        assert_eq!(crc32(b"a"), 0xE8B7_BE43);
        assert_eq!(hex8(crc32(b"123456789")), "cbf43926");
    }

    #[test]
    fn accumulator_matches_one_shot_in_chunks() {
        let data: Vec<u8> = (0..5000u32).map(|i| (i * 37 % 251) as u8).collect();
        let one = crc32(&data);
        let mut acc = Crc32Acc::new();
        acc.begin();
        for chunk in data.chunks(97) {
            acc.update(chunk);
        }
        assert_eq!(acc.finish(), one);
        assert_eq!(acc.bytes(), data.len() as u64);
        // 重置后重新累计得到同样结果
        acc.begin();
        acc.update(&data);
        assert_eq!(acc.finish(), one);
    }

    #[test]
    fn utf8_multibyte_is_byte_exact() {
        // "血羔晚祷" 的 UTF-8 字节
        let s = "血羔晚祷";
        assert_eq!(crc32(s.as_bytes()), crc32(&[0xE8, 0xA1, 0x80, 0xE7, 0xBE, 0x94, 0xE6, 0x99, 0x9A, 0xE7, 0xA5, 0xB7]));
        assert_ne!(crc32(s.as_bytes()), crc32("血羔晚祷!".as_bytes()));
    }
}