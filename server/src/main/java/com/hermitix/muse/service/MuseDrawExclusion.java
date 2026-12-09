package com.hermitix.muse.service;

import com.hermitix.muse.model.MuseMaterial;

import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;

/**
 * 显式负反馈「换一批／不喜欢」的池过滤（2026-12-09 第八批）。
 *
 * 独立成小模块的原因：MuseService 已是全仓最大文件（规则22 ≤800 行），把过滤逻辑放在这里
 * 可让主文件只留一行调用，避免主文件继续膨胀。
 *
 * 语义：用户点名「不要」的素材从池中移除；**缺省/空集 ⇒ 池原样返回**（默认行为与既有完全一致，
 * 故 oracle 向量零影响）。应用位置在**池装载后、偏好解析前**——用户显式否定高于偏好：
 * 即便某素材在白名单里，被排除后也不参与抽卡（白名单严格模式命中 0 时按 FUNC-09 失败并提示）。
 */
final class MuseDrawExclusion {

    private MuseDrawExclusion() {
    }

    /** 排除集（去空白、去空串、去重；null 视为空集）。 */
    static Set<String> ids(List<String> raw) {
        if (raw == null || raw.isEmpty()) return Set.of();
        Set<String> ids = new LinkedHashSet<>();
        for (String id : raw) {
            if (id != null && !id.isBlank()) ids.add(id.trim());
        }
        return Set.copyOf(ids);
    }

    /**
     * 按排除集过滤池；排除集为空时原样返回（不复制、不改顺序）。
     *
     * 注意：返回**可变**列表——调用方随后要对池排序（pool.sort），若返回不可变列表会抛
     * UnsupportedOperationException（Stream.toList() 产出的正是不可变列表）。
     */
    static List<MuseMaterial> withoutExcluded(List<MuseMaterial> pool, Set<String> excluded) {
        if (excluded.isEmpty()) return pool;
        List<MuseMaterial> kept = new java.util.ArrayList<>(pool.size());
        for (MuseMaterial material : pool) {
            if (!excluded.contains(material.getId())) kept.add(material);
        }
        return kept;
    }
}