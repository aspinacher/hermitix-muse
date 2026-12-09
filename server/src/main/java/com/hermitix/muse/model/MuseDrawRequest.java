package com.hermitix.muse.model;

import java.util.List;

/**
 * 抽卡请求：purposeId 走目的的词条组合通道，与 categories 直传通道互斥。
 * tags 为标签筛选（V11）：与 categories 同时给出时取交集（先按分类、再按标签过滤），空/缺省 = 不筛选；与 purposeId 互斥。
 * preferenceIds 为偏好收窄：null = 适用该目的（或全局）的全部启用偏好；空列表 = 显式不带任何偏好。
 *
 * excludeMaterialIds 为**显式负反馈**（2026-12-09 第八批）：用户在结果里点「换一批／不喜欢」后，
 * 被点名的素材 id 集合，抽卡时从池中移除。缺省/空 = 不排除（**默认行为与既有完全一致**，
 * 故 oracle 向量零影响）。语义优先级：用户的显式否定高于偏好——即便某素材在白名单里，被排除后也不参与抽卡。
 */
public record MuseDrawRequest(List<String> categories, List<String> tags, int count, String format, boolean online,
                              String query, Long seed, String purposeId, List<String> preferenceIds,
                              List<String> excludeMaterialIds) {

    /**
     * 兼容构造器（不带排除集）：既有调用点（测试与内部）**一行不改**即可继续编译，
     * 排除集按「不排除」处理。避免为一个可选字段改动 50+ 处构造调用。
     */
    public MuseDrawRequest(List<String> categories, List<String> tags, int count, String format, boolean online,
                           String query, Long seed, String purposeId, List<String> preferenceIds) {
        this(categories, tags, count, format, online, query, seed, purposeId, preferenceIds, null);
    }

    /** 排除集（去空白、去空串、去重；null 视为空集）。 */
    public java.util.Set<String> excludedMaterialIdSet() {
        if (excludeMaterialIds == null) return java.util.Set.of();
        java.util.Set<String> ids = new java.util.LinkedHashSet<>();
        for (String id : excludeMaterialIds) {
            if (id != null && !id.isBlank()) ids.add(id.trim());
        }
        return java.util.Set.copyOf(ids);
    }
}