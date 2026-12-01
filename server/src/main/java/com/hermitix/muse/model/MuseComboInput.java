package com.hermitix.muse.model;

import java.util.List;

/**
 * 组合写入载荷（V13）：PUT 全量更新，槽位按数组顺序整体替换（slot_index = 数组下标，0 起）。
 * 槽位候选来源（entryIds / categoryId / tagFilter）至少一种非空由服务端校验；
 * tagFilter 与偏好 tagRule 同构（{"include":[], "exclude":[]}），值为标签 ID。
 */
public record MuseComboInput(String name, String description, List<ComboSlotSpec> slots) {

    /** 槽位规格：count 缺省 = 1（服务端夹取到 [1, combo.slot.count.max]）。 */
    public record ComboSlotSpec(String name, String categoryId, TagFilter tagFilter,
                                List<String> entryIds, Integer count) { }

    /** 维度约束：include 命中保留、exclude 命中剔除，exclude 优先。 */
    public record TagFilter(List<String> include, List<String> exclude) { }
}
