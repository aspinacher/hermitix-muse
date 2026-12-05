//! 离线抽卡内核（CLI S3 均匀路径 / S4 偏好路径）：`java-random-v1` 与 `java-random-w1` 的 Rust 移植。
//!
//! 与服务端 `MuseService` 的流式约定逐字节对齐（oracle 向量守护，见 `evals/draw-vectors.json`
//! 与 `evals/preference-draw-vectors.json`）：
//! 1. 一个 `java.util.Random(seed)` 实例按「请求分类顺序」逐类消费随机流（分类顺序即用户传入顺序，服务端不排序）；
//! 2. 每类池按词条 ID 字典序重排（ASCII ID 下与 Java `String.compareTo` 一致）；
//! 3. 均匀路径：降序 Fisher-Yates（`index` 从 `size-1` 到 1，`other = nextInt(index+1)`）取前 `count`；
//! 4. 偏好路径（`prefs` 子模块）：白名单/排除/权重四阶段解析后，加权走指数键无放回抽样；
//! 5. `catalogFingerprint` = SHA-256（分类 ID 无分隔符 + 每词条 13 字段逐字段 0x1F 分隔，null → 单字节 0x00）；
//!    加权路径并入生效偏好摘要（`preferenceAwareFingerprint`）。
//!
//! 输入形态规范化（服务端 `MuseService.catalogFingerprint` 逐字节对齐的两个真实数据陷阱）：
//! - `updatedAt == null` 时服务端哈希 **空串**（`getUpdatedAt() == null ? "" : …`），非 0x00 空标记；
//! - `updatedAt` 序列化走 `LocalDateTime.toString()`——秒/分钟为零时省略（`T00:00:00`→`T00`、
//!   `T00:05:00`→`T00:05`），而 API 层恒输出完整 `HH:mm:ss`；离线侧由 API 字符串反向折叠。
//!
//! 覆盖范围：均匀路径、偏好链路径（S4）、目的通道池组装（S5）、组合通道（S6：`combo` 子模块，
//! slot_seed 派生 + 槽内均匀 + 组合快照指纹）与标签筛选通道（S7：`tags` 子模块，合并链归一 +
//! 组内并集/组间交集）；不含联网补全与生成回退（离线无生成能力）。

pub mod combo;
pub mod prefs;
pub mod tags;

use crate::AppliedPreference;
use crate::Material;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// java-random-v1 均匀路径算法标识（与服务端 `MuseService.DRAW_ALGORITHM` 一致）。
pub const ALGORITHM: &str = "java-random-v1";
/// java-random-w1 加权路径算法标识（与服务端 `MuseService.DRAW_ALGORITHM_WEIGHTED` 一致）。
pub const ALGORITHM_WEIGHTED: &str = "java-random-w1";

/// `java.util.Random` 48-bit LCG 等价实现（`new Random(seed)` + `nextInt(bound)`）。
///
/// 边界说明：Java 状态仅 48 位，故高位不同的种子会碰撞（如 `0` 与 `Long.MIN_VALUE`
/// 序列相同、`-1` 与 `Long.MAX_VALUE` 序列相同）——这是 Java 原生语义，按兼容处理。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaRandom {
    state: u64,
}

impl JavaRandom {
    pub const MULTIPLIER: u64 = 0x5DEEC_E66D;
    pub const ADDEND: u64 = 0xB;
    pub const MASK: u64 = (1u64 << 48) - 1;

    /// 等价于 `new Random(seed)`：`state = (seed ^ multiplier) & mask`。
    pub fn new(seed: i64) -> Self {
        Self { state: ((seed as u64) ^ Self::MULTIPLIER) & Self::MASK }
    }

    /// 等价于 `Random.next(bits)`：推进 LCG 一次，取新状态高 `bits` 位（`(int)` 截断语义）。
    pub fn next(&mut self, bits: u32) -> i32 {
        self.state = self.state.wrapping_mul(Self::MULTIPLIER).wrapping_add(Self::ADDEND) & Self::MASK;
        (self.state >> (48 - bits)) as i32
    }

    /// 等价于 `Random.nextInt(bound)`（`bound > 0`）：2 的幂快速路径 + 拒绝采样修正取模偏差。
    pub fn next_int(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "bound must be positive");
        let mut r = self.next(31);
        let m = bound - 1;
        if (bound & m) == 0 {
            r = ((i64::from(bound) * i64::from(r)) >> 31) as i32;
        } else {
            let mut u = r;
            loop {
                r = u % bound;
                if !(u - r + m < 0) {
                    break;
                }
                u = self.next(31);
            }
        }
        r
    }

    /// 等价于 `Random.nextDouble()`：`((long) next(26) << 27) + next(5)` 乘 `2^-53`。
    /// next(bits) 为无符号右移，两个分量均非负，结果 ∈ [0, 1)。
    pub fn next_double(&mut self) -> f64 {
        let high = i64::from(self.next(26)) << 27;
        let low = i64::from(self.next(5));
        ((high + low) as f64) / ((1u64 << 53) as f64)
    }
}

/// 离线分类输入：分类 ID、展示名（错误信息用）与候选池（顺序任意，内部按 ID 重排）。
#[derive(Debug, Clone)]
pub struct OfflineCategory {
    pub id: String,
    pub label: String,
    pub pool: Vec<Material>,
}

/// 单轮抽卡组（与 `DrawGroup` 同构：第 N 轮 × 各分类一件）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineGroup {
    pub index: u32,
    pub items: Vec<Material>,
}

/// 离线抽卡结果：每分类命中序列、按轮重组的分组、算法标识与目录/偏好指纹。
#[derive(Debug, Clone, PartialEq)]
pub struct OfflineDraw {
    /// 每分类按抽卡顺序选中的词条（key = 分类 ID，顺序 = 请求顺序）。
    pub selected: Vec<(String, Vec<Material>)>,
    pub groups: Vec<OfflineGroup>,
    pub fingerprint: String,
    /// 本次抽卡算法标识：均匀路径 java-random-v1；任一分类走加权则为 java-random-w1。
    pub algorithm: String,
    /// 本次抽卡实际参与的偏好（分类槽位 × 全序展开，应用序）；无偏好时为空。
    pub applied: Vec<AppliedPreference>,
}

/// 离线抽卡前置条件不满足（池不足/偏好链无法满足取数）。
#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum OfflineError {
    #[error("分类「{label}」当前只有 {size} 个候选词条，无法无重复抽取 {count} 轮；请减少数量或更换词条组合")]
    PoolTooSmall { label: String, size: usize, count: usize },
    #[error("槽位「{name}」仅有 {size} 个候选词条，无法无重复抽取 {count} 张；请调整槽位或补充词条")]
    SlotPoolTooSmall { name: String, size: usize, count: usize },
    #[error("组合「{name}」没有槽位")]
    ComboNoSlots { name: String },
    #[error("标签筛选未启用")]
    TagFilterDisabled,
    #[error("标签筛选最多 {max} 个")]
    TagFilterTooMany { max: i64 },
    #[error("标签不存在: {name}")]
    TagNotFound { name: String },
    #[error("标签已停用: {name}")]
    TagDisabled { name: String },
    #[error("标签合并链异常: {name}")]
    TagMergeChainBroken { name: String },
    #[error("标签合并目标缺失: {name}")]
    TagMergeTargetMissing { name: String },
    #[error("分类「{label}」与标签组合没有交集")]
    TagNoIntersection { label: String },
    #[error("抽卡数量必须大于 0")]
    InvalidCount,
    #[error("白名单偏好命中词条仅 {filtered} 条，不足 {count} 轮：{names}；请减少数量或调整白名单")]
    WhitelistTooSmall { filtered: usize, count: usize, names: String },
    #[error("排除偏好「{name}」剔除 {removed} 条后仅剩 {left} 条，不足 {count} 轮；请减少数量或放宽排除条件")]
    ExcludeTooSmall { name: String, removed: usize, left: usize, count: usize },
    #[error("抽卡目的「{name}」未配置任何词条")]
    PurposeNoTerms { name: String },
    #[error("抽卡目的「{name}」的词条均已停用，无法抽卡")]
    PurposeAllDisabled { name: String },
    #[error("抽卡目的包含重复词条: {id}")]
    PurposeDuplicateTerm { id: String },
    #[error("偏好不存在、已停用或不适用于本次抽卡（本地缓存口径）：{ids}；如刚变更偏好，请先运行 musectl bootstrap --with-pools 刷新缓存")]
    PreferenceNotApplicable { ids: String },
}

/// 离线均匀抽卡（`java-random-v1` 均匀路径的服务端等价实现）。
///
/// - 分类顺序 = 传入顺序（镜像服务端 `validateCategories` 保序）；
/// - 池不足时报 [`OfflineError::PoolTooSmall`]（与服务端 400 文案一致）；
/// - 无随机源缺省：seed 由调用方给定（CLI `--seed` 缺省时由离线侧显式报错指引，不自行生成）。
pub fn offline_uniform_select(
    categories: &[OfflineCategory],
    seed: i64,
    count: usize,
) -> Result<OfflineDraw, OfflineError> {
    if count == 0 {
        return Err(OfflineError::InvalidCount);
    }
    let mut random = JavaRandom::new(seed);
    let mut selected: Vec<(String, Vec<Material>)> = Vec::with_capacity(categories.len());
    // 指纹输入 = 每分类排序后的完整生效池（洗牌前，与服务端 pools 快照一致）。
    let mut pools: Vec<(String, Vec<Material>)> = Vec::with_capacity(categories.len());
    for category in categories {
        let mut pool = category.pool.clone();
        pool.sort_by(|a, b| a.id.cmp(&b.id));
        if pool.len() < count {
            return Err(OfflineError::PoolTooSmall {
                label: category.label.clone(),
                size: pool.len(),
                count,
            });
        }
        pools.push((category.id.clone(), pool.clone()));
        // 降序 Fisher-Yates：与服务端 shuffle() 逐字节同流。
        let taken = uniform_take(&mut pool, &mut random, count);
        selected.push((category.id.clone(), taken));
    }
    Ok(OfflineDraw {
        fingerprint: catalog_fingerprint_of_pools(&pools),
        algorithm: ALGORITHM.to_string(),
        applied: Vec::new(),
        groups: build_groups(&selected),
        selected,
    })
}

/// 离线目的池组装（S5）：目的词条（缓存快照顺序 = API `termIds` 顺序 = `sort_order, material_id`）
/// 经池快照反查所属分类并分组。
///
/// 与服务端 `MuseService.draw` 目的通道逐字节对齐的口径：
/// - 仅保留启用池内的词条（服务端 `liveTerms` 过滤 DISABLED 同语义；池快照即启用池）；
/// - 分类顺序 = 各类别在词条序列中**首次出现的顺序**（服务端 `purposePool` LinkedHashMap 口径，
///   共享随机流按此序消费——与 legacy 通道「用户传入顺序」不同源，不可排序替代）；
/// - 空词条 / 全停用 / 重复词条分别镜像服务端 400 文案（调用方映射退出码）。
pub fn offline_purpose_categories(
    purpose_name: &str,
    term_ids: &[String],
    pools: &HashMap<String, Vec<Material>>,
    labels: &HashMap<String, String>,
) -> Result<Vec<OfflineCategory>, OfflineError> {
    if term_ids.is_empty() {
        return Err(OfflineError::PurposeNoTerms { name: purpose_name.to_string() });
    }
    // 反查索引：词条 ID →（分类 ID, 词条）。池快照键即 bootstrap 分类全集，命中即分类已知。
    // 生产库词条 ID 全局唯一；病态快照（同 ID 跨池重复）固定按分类 ID 字典序取先，保证确定性。
    let mut index: HashMap<&str, (&str, Material)> = HashMap::new();
    let mut pool_keys: Vec<&str> = pools.keys().map(String::as_str).collect();
    pool_keys.sort_unstable();
    for category in pool_keys {
        for material in &pools[category] {
            index
                .entry(material.id.as_str())
                .or_insert_with(|| (category, material.clone()));
        }
    }
    let mut order: Vec<&str> = Vec::new();
    let mut grouped: HashMap<&str, Vec<Material>> = HashMap::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for term in term_ids {
        // 检重仅对命中词条执行（服务端对 liveTerms 去重；停用词条不参与）
        if let Some((category, material)) = index.get(term.as_str()) {
            if !seen.insert(term.as_str()) {
                return Err(OfflineError::PurposeDuplicateTerm { id: term.clone() });
            }
            let entry = grouped.entry(*category).or_insert_with(|| {
                order.push(category);
                Vec::new()
            });
            entry.push(material.clone());
        }
    }
    if grouped.is_empty() {
        return Err(OfflineError::PurposeAllDisabled { name: purpose_name.to_string() });
    }
    Ok(order
        .into_iter()
        .map(|category| OfflineCategory {
            id: category.to_string(),
            label: labels.get(category).cloned().unwrap_or_else(|| category.to_string()),
            pool: grouped.remove(category).unwrap_or_default(),
        })
        .collect())
}

/// 指纹输入累积：分类 ID（无分隔符）+ 每词条 13 字段逐字段 0x1F 分隔（均匀与偏好路径共用）。
pub(crate) fn digest_pool(hasher: &mut Sha256, category_id: &str, pool: &[Material]) {
    hasher.update(category_id.as_bytes());
    for item in pool {
        update_field(hasher, Some(item.id.as_str()));
        update_field(hasher, Some(item.name.as_str()));
        update_field(hasher, Some(item.summary.as_str()));
        update_field(hasher, Some(item.tags.join(",").as_str()));
        update_field(hasher, Some(item.source.as_str()));
        update_field(hasher, item.source_url.as_deref());
        update_field(hasher, item.appearance.as_deref());
        update_field(hasher, item.personality.as_deref());
        update_field(hasher, item.background.as_deref());
        update_field(hasher, item.abilities.as_deref());
        update_field(hasher, item.habits.as_deref());
        update_field(hasher, item.relations.as_deref());
        update_field(hasher, Some(server_updated_at(item.updated_at.as_deref()).as_str()));
    }
}

/// 目录指纹（`catalogFingerprint`）：按分类顺序累积各分类排序后生效池。
pub(crate) fn catalog_fingerprint_of_pools(pools: &[(String, Vec<Material>)]) -> String {
    let mut hasher = Sha256::new();
    for (id, pool) in pools {
        digest_pool(&mut hasher, id, pool);
    }
    to_lower_hex(hasher.finish())
}

/// 按轮重组（第 N 轮 × 各分类一件；分类顺序 = 请求顺序）。
pub(crate) fn build_groups(selected: &[(String, Vec<Material>)]) -> Vec<OfflineGroup> {
    let count = selected.first().map(|(_, items)| items.len()).unwrap_or(0);
    let mut groups = Vec::with_capacity(count);
    for index in 0..count {
        let items = selected
            .iter()
            .map(|(_, items)| items[index].clone())
            .collect::<Vec<_>>();
        groups.push(OfflineGroup { index: index as u32 + 1, items });
    }
    groups
}

/// 降序 Fisher-Yates 取前 count（池须已按 ID 排序且 `len() >= count`；与服务端 shuffle 同流）。
pub(crate) fn uniform_take(
    sorted_pool: &mut Vec<Material>,
    random: &mut JavaRandom,
    count: usize,
) -> Vec<Material> {
    for index in (1..sorted_pool.len()).rev() {
        let other = random.next_int(index as i32 + 1) as usize;
        sorted_pool.swap(index, other);
    }
    sorted_pool.drain(..count).collect()
}

/// 服务端 `updateDigest` 移植：null → 单字节 0x00，否则 UTF-8 字节，随后统一 0x1F 分隔。
pub(crate) fn update_field(hasher: &mut Sha256, value: Option<&str>) {
    match value {
        None => hasher.update(&[0u8]),
        Some(text) => hasher.update(text.as_bytes()),
    }
    hasher.update(&[0x1F]);
}

/// `updatedAt` 的服务端口径规范化（`MuseService.catalogFingerprint` 对齐）：
/// 1. `None` → 空串（服务端 `getUpdatedAt() == null ? "" : …`，非 0x00 空标记）；
/// 2. 非空值折叠为 `LocalDateTime.toString()` 形态：秒为零且无小数时省略 `:ss`，
///    分钟与秒均为零时进一步省略 `:mm`（API 层恒输出完整 `HH:mm:ss`，需反向还原）。
fn server_updated_at(value: Option<&str>) -> String {
    let Some(text) = value else {
        return String::new();
    };
    let Some((date, time)) = text.split_once('T') else {
        return text.to_string();
    };
    let parts: Vec<&str> = time.split(':').collect();
    if parts.len() != 3 {
        return text.to_string(); // 非 HH:MM:SS 形态（带小数/偏移/缺秒）保持原样
    }
    let [hour, minute, second] = [parts[0], parts[1], parts[2]];
    if second != "00" {
        return text.to_string();
    }
    if minute == "00" {
        format!("{date}T{hour}")
    } else {
        format!("{date}T{hour}:{minute}")
    }
}

pub(crate) fn to_lower_hex(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(char::from_digit(byte as u32 >> 4, 16).unwrap_or('0'));
        out.push(char::from_digit(byte as u32 & 0xF, 16).unwrap_or('0'));
    }
    out
}

/// 零依赖 SHA-256（FIPS 180-4）；oracle 向量指纹与服务端 `MessageDigest` 输出逐字节一致。
#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buffered: usize,
    length: u64,
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buffer: [0u8; 64],
            buffered: 0,
            length: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        if self.buffered > 0 {
            let need = 64 - self.buffered;
            let take = need.min(data.len());
            self.buffer[self.buffered..self.buffered + take].copy_from_slice(&data[..take]);
            self.buffered += take;
            data = &data[take..];
            if self.buffered == 64 {
                let block = self.buffer;
                self.process(&block);
                self.buffered = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.process(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffered = data.len();
        }
    }

    pub fn finish(mut self) -> [u8; 32] {
        let bits = self.length.wrapping_mul(8);
        self.update(&[0x80]);
        while self.buffered != 56 {
            self.update(&[0x00]);
        }
        let length_bytes = bits.to_be_bytes();
        self.update(&length_bytes);
        debug_assert_eq!(self.buffered, 0);
        let mut out = [0u8; 32];
        for (index, word) in self.state.iter().enumerate() {
            out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn process(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for index in 0..16 {
            w[index] = u32::from_be_bytes([
                block[index * 4],
                block[index * 4 + 1],
                block[index * 4 + 2],
                block[index * 4 + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7) ^ w[index - 15].rotate_right(18) ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17) ^ w[index - 2].rotate_right(19) ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        let deltas = [a, b, c, d, e, f, g, h];
        for (slot, delta) in self.state.iter_mut().zip(deltas) {
            *slot = slot.wrapping_add(delta);
        }
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn material(id: &str) -> Material {
        Material {
            id: id.to_string(),
            category: "character".to_string(),
            name: format!("name-{id}"),
            summary: format!("summary-{id}"),
            source: "seed".to_string(),
            source_url: None,
            tags: vec![format!("tag-{id}")],
            status: "ENABLED".to_string(),
            owner_user_id: None,
            seed_batch: None,
            appearance: None,
            personality: None,
            background: None,
            abilities: None,
            habits: None,
            relations: None,
            current_status: None,
            slot_name: None,
            created_at: None,
            updated_at: Some("2026-01-01T00:00:01".to_string()),
        }
    }

    fn pool(size: usize) -> Vec<Material> {
        (0..size).map(|index| material(&format!("m{index:04}"))).collect()
    }

    /// 指定分类、显式词条 ID 的池（与 pool() 的固定 ID 段互补，用于跨分类互斥 ID 夹具）。
    fn pool_with_ids(category: &str, ids: &[&str]) -> Vec<Material> {
        ids.iter()
            .map(|id| {
                let mut item = material(id);
                item.category = category.to_string();
                item
            })
            .collect()
    }

    #[test]
    fn java_random_next_int_matches_jvm_golden_sequences() {
        // 黄金序列由本机 JDK 25 实跑 java.util.Random 生成（GoldenRandom.java）。
        let cases: &[(i64, &[i32])] = &[
            (0, &[60, 48, 29, 47, 15, 53]),
            (1, &[85, 88, 47, 13, 54, 4]),
            (-1, &[13, 25, 79, 39, 4, 38]),
            (42, &[30, 63, 48, 84, 70, 25]),
            (1234567890123, &[10, 30, 78, 79, 48, 65]),
        ];
        for (seed, expected) in cases {
            let mut random = JavaRandom::new(*seed);
            let actual: Vec<i32> = (0..expected.len()).map(|_| random.next_int(100)).collect();
            assert_eq!(actual, *expected, "nextInt(100) sequence for seed {seed}");
        }
        // 小 bound + 高位种子碰撞（48 位状态语义）。
        let mut random = JavaRandom::new(i64::MIN);
        assert_eq!(
            (0..4).map(|_| random.next_int(7)).collect::<Vec<_>>(),
            vec![5, 2, 4, 2]
        );
        assert_eq!(JavaRandom::new(7).next_int(1), 0, "nextInt(1) 恒 0（2 的幂快速路径）");
    }

    #[test]
    fn sha256_matches_published_digest_vectors() {
        assert_eq!(
            to_lower_hex({
                let mut hasher = Sha256::new();
                hasher.update(b"");
                hasher.finish()
            }),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            to_lower_hex({
                let mut hasher = Sha256::new();
                hasher.update(b"abc");
                hasher.finish()
            }),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // 跨块边界（>64 字节）与逐段 update 一致性。
        let mut chunked = Sha256::new();
        for chunk in b"the quick brown fox jumps over the lazy dog".chunks(7) {
            chunked.update(chunk);
        }
        let mut whole = Sha256::new();
        whole.update(b"the quick brown fox jumps over the lazy dog");
        assert_eq!(chunked.finish(), whole.finish());
    }

    #[test]
    fn offline_select_sorts_pool_by_id_before_shuffle() {
        // 同一池不同传入顺序 → 同一结果（排序确定性）。
        let forward = pool(12);
        let mut reversed = pool(12);
        reversed.reverse();
        let a = vec![OfflineCategory {
            id: "character".to_string(),
            label: "人物".to_string(),
            pool: forward,
        }];
        let b = vec![OfflineCategory {
            id: "character".to_string(),
            label: "人物".to_string(),
            pool: reversed,
        }];
        let first = offline_uniform_select(&a, 42, 3).expect("select");
        let second = offline_uniform_select(&b, 42, 3).expect("select");
        assert_eq!(first.groups, second.groups);
        assert_eq!(first.fingerprint, second.fingerprint);
        // 同 seed 复现；异 seed 不同（确定性 + 敏感性）。
        assert_eq!(
            first.groups,
            offline_uniform_select(&a, 42, 3).expect("select").groups
        );
        assert_ne!(
            first.groups,
            offline_uniform_select(&a, 43, 3).expect("select").groups
        );
    }

    #[test]
    fn offline_select_shares_random_stream_across_categories() {
        // 共享随机流：两类同时抽 vs 逐类抽的消耗顺序固定为请求顺序。
        let categories = vec![
            OfflineCategory {
                id: "character".to_string(),
                label: "人物".to_string(),
                pool: pool(10),
            },
            OfflineCategory {
                id: "weapon".to_string(),
                label: "兵器".to_string(),
                pool: pool(8),
            },
        ];
        let result = offline_uniform_select(&categories, 99, 2).expect("select");
        assert_eq!(result.selected.len(), 2);
        assert_eq!(result.selected[0].1.len(), 2);
        assert_eq!(result.groups.len(), 2);
        assert_eq!(result.groups[0].items.len(), 2, "每组每分类一件");
        assert_eq!(result.groups[0].items[0].id, result.selected[0].1[0].id);
    }

    #[test]
    fn offline_select_pool_too_small_mirrors_server_error() {
        let categories = vec![OfflineCategory {
            id: "plant".to_string(),
            label: "植物".to_string(),
            pool: pool(2),
        }];
        assert_eq!(
            offline_uniform_select(&categories, 1, 3),
            Err(OfflineError::PoolTooSmall {
                label: "植物".to_string(),
                size: 2,
                count: 3
            })
        );
        assert_eq!(
            offline_uniform_select(&categories, 1, 0),
            Err(OfflineError::InvalidCount)
        );
    }

    #[test]
fn fingerprint_normalizes_updated_at_to_server_semantics() {
    // 服务端口径（MuseService.catalogFingerprint）：
    // - null updatedAt 哈希空串（非 0x00 空标记）——曾因此整库指纹漂移（10:28 现网 parity 冒烟失配）；
    // - LocalDateTime.toString() 零秒省略：T00:00:00→T00、T00:05:00→T00:05（API 恒输出完整 HH:mm:ss）。
    let with_updated_at = |value: Option<&str>| {
        let mut materials = pool(3);
        for material in materials.iter_mut() {
            material.updated_at = value.map(str::to_string);
        }
        materials
    };
    let categories = |pool: Vec<Material>| {
        vec![OfflineCategory {
            id: "character".to_string(),
            label: "人物".to_string(),
            pool,
        }]
    };
    let fingerprint = |value: Option<&str>| {
        offline_uniform_select(&categories(with_updated_at(value)), 7, 2)
            .expect("select")
            .fingerprint
    };
    let ids = |value: Option<&str>| {
        offline_uniform_select(&categories(with_updated_at(value)), 7, 2)
            .expect("select")
            .selected
            .iter()
            .map(|(_, items)| items.iter().map(|item| item.id.clone()).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };

    // null 与空串同指纹（服务端三元等价）。
    assert_eq!(fingerprint(None), fingerprint(Some("")));
    // 零秒折叠：完整串与折叠串同指纹；分钟为零折叠到小时。
    assert_eq!(fingerprint(Some("2026-01-01T00:00:00")), fingerprint(Some("2026-01-01T00")));
    assert_eq!(fingerprint(Some("2026-01-01T00:05:00")), fingerprint(Some("2026-01-01T00:05")));
    // 非零秒保持原样，且与零秒串可区分。
    assert_ne!(fingerprint(Some("2026-01-01T00:00:00")), fingerprint(Some("2026-01-01T00:00:01")));
    // 选区不受时间戳形态影响。
    assert_eq!(ids(Some("2026-01-01T00:00:00")), ids(Some("2026-01-01T00")));
}

#[test]
fn server_updated_at_collapses_zero_seconds_like_local_date_time() {
    assert_eq!(server_updated_at(None), "");
    assert_eq!(server_updated_at(Some("2026-01-01T00:00:00")), "2026-01-01T00");
    assert_eq!(server_updated_at(Some("2026-01-01T00:05:00")), "2026-01-01T00:05");
    assert_eq!(server_updated_at(Some("2026-01-01T00:05:03")), "2026-01-01T00:05:03");
    assert_eq!(server_updated_at(Some("2026-01-01T13:11:01")), "2026-01-01T13:11:01");
    // 非标准形态（无 T / 带小数 / 缺秒）原样返回，不做猜测性改写。
    assert_eq!(server_updated_at(Some("2026-01-01")), "2026-01-01");
    assert_eq!(server_updated_at(Some("2026-01-01T00:00:00.500")), "2026-01-01T00:00:00.500");
    assert_eq!(server_updated_at(Some("2026-01-01T00:00")), "2026-01-01T00:00");
}

    fn labels_map() -> HashMap<String, String> {
        HashMap::from([
            ("character".to_string(), "人物".to_string()),
            ("weapon".to_string(), "兵器".to_string()),
        ])
    }

    #[test]
    fn offline_purpose_categories_group_by_first_appearance() {
        // 分类顺序 = 词条序列首现顺序（服务端 purposePool LinkedHashMap 口径；共享随机流按此序消费）。
        let pools: HashMap<String, Vec<Material>> = HashMap::from([
            (
                "character".to_string(),
                pool_with_ids("character", &["m0000", "m0001", "m0004", "m0005"]),
            ),
            ("weapon".to_string(), pool_with_ids("weapon", &["m0002", "m0003", "m0006"])),
        ]);
        let terms: Vec<String> =
            ["m0002", "m0001", "m0003", "m0000"].iter().map(|id| (*id).to_string()).collect();
        let categories =
            offline_purpose_categories("冒烟目的", &terms, &pools, &labels_map()).expect("assembly");
        let ids: Vec<&str> = categories.iter().map(|category| category.id.as_str()).collect();
        assert_eq!(ids, vec!["weapon", "character"], "weapon 词条先出现");
        assert_eq!(
            categories[0].pool.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["m0002", "m0003"]
        );
        assert_eq!(
            categories[1].pool.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["m0001", "m0000"]
        );
        assert_eq!(categories[0].label, "兵器", "label 取自分类标签");
    }

    #[test]
    fn offline_purpose_categories_mirrors_server_error_paths() {
        let pools: HashMap<String, Vec<Material>> =
            HashMap::from([("character".to_string(), pool(3))]);
        // 未配置词条 / 全过滤（停用或已删）/ 重复词条（仅命中才检重，服务端 liveTerms 去重口径）。
        let error = offline_purpose_categories("空目的", &[], &pools, &labels_map())
            .expect_err("no terms must fail");
        assert_eq!(error, OfflineError::PurposeNoTerms { name: "空目的".to_string() });
        let error = offline_purpose_categories(
            "停用目的",
            &["gone-1".to_string(), "gone-2".to_string()],
            &pools,
            &labels_map(),
        )
        .expect_err("all disabled must fail");
        assert_eq!(error, OfflineError::PurposeAllDisabled { name: "停用目的".to_string() });
        let error = offline_purpose_categories(
            "重复目的",
            &["m0000".to_string(), "m0000".to_string()],
            &pools,
            &labels_map(),
        )
        .expect_err("duplicate term must fail");
        assert_eq!(error, OfflineError::PurposeDuplicateTerm { id: "m0000".to_string() });
        // 被过滤的重复 ID 不触发检重（服务端同序：先过滤 DISABLED 再去重）。
        let terms = vec!["gone".to_string(), "gone".to_string(), "m0001".to_string()];
        let categories =
            offline_purpose_categories("半停用目的", &terms, &pools, &labels_map()).expect("assembly");
        assert_eq!(categories.len(), 1);
        assert_eq!(categories[0].pool.len(), 1);
    }
}
