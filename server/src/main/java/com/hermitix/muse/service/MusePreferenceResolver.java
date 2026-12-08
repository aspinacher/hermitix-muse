package com.hermitix.muse.service;

import com.hermitix.muse.model.MuseMaterial;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import java.util.function.BiConsumer;

/**
 * 偏好池变换纯逻辑（V9）：白名单定 membership →（无白名单时）生成回退 → 排除剔除 → 权重叠乘钳制。
 * 三阶段语义与《抽卡偏好配置设计》§4/§5/§7 一致；不触碰 IO，输入为已解析的 Loaded 定义与基础池（按词条 ID 排序）。
 * 池不足时：strict=true 抛 IllegalArgumentException（指名偏好）；strict=false 丢弃该偏好并写 warning。
 * 全部权重相等时 weighted=false，调用方走原均匀快路径（零退化）。
 */
public final class MusePreferenceResolver {
    private MusePreferenceResolver() { }

    /** 已解析的单条偏好：selector/params 已从 JSON 展开，失效词条已剔除，权重已换算为倍率。 */
    public record Loaded(String id, String name, String purposeId, String scope, String category, String mode,
                         Set<String> entryIds, List<String> tagInclude, List<String> tagExclude,
                         boolean strict, boolean union, double boost, double decay, double cap,
                         int priority, LocalDateTime createdAt) { }

    /** 单条偏好在某分类槽位的生效记录；effect ∈ applied / ignored / no-op。 */
    public record Applied(String id, String name, String mode, String scope, String category,
                          String effect, int matchedCount, List<String> hitIds) { }

    /** 解析结果：变换后的池、权重表（weighted=false 时为 null）、生效记录与 warning。 */
    public record Outcome(List<MuseMaterial> pool, boolean weighted, double[] weights,
                          List<Applied> applied, List<String> warnings, boolean whitelistApplied) { }

    /** 生成回退钩子：仅 legacy 通道（无白名单生效时）调用，实现为虚构分类补池。 */
    @FunctionalInterface public interface GenerationFallback {
        void ensure(String categoryId, List<MuseMaterial> pool, int count);
    }

    public static Outcome resolve(String categoryId, List<MuseMaterial> basePool, List<Loaded> chain, int count,
                                  double weightMin, double weightMax, boolean warnOnFallback,
                                  GenerationFallback generation) {
        List<MuseMaterial> pool = new ArrayList<>(basePool);
        List<Applied> applied = new ArrayList<>();
        List<String> warnings = new ArrayList<>();

        // 阶段一：白名单决定 membership（intersect 组先取交，再与 union 组求并；权重不能复活被筛除词条）。
        boolean whitelistApplied = false;
        List<Loaded> whitelists = byMode(chain, "whitelist");
        if (!whitelists.isEmpty()) {
            List<Loaded> active = new ArrayList<>(whitelists);
            List<MuseMaterial> filtered = pool;
            while (true) {
                filtered = applyWhitelist(pool, active);
                if (filtered.size() >= count || active.isEmpty()) break;
                List<Loaded> nonStrict = byStrict(active, false);
                if (nonStrict.isEmpty()) {
                    throw new IllegalArgumentException("白名单偏好命中词条仅 " + filtered.size()
                            + " 条，不足 " + count + " 轮：" + names(active) + "；请减少数量或调整白名单");
                }
                for (Loaded dropped : nonStrict) {
                    active.remove(dropped);
                    applied.add(new Applied(dropped.id(), dropped.name(), dropped.mode(), dropped.scope(), categoryId,
                            "ignored", 0, List.of()));
                    if (warnOnFallback) warnings.add("偏好「" + dropped.name() + "」因池不足已忽略（strict=false）");
                }
            }
            if (!active.isEmpty()) {
                pool = filtered;
                whitelistApplied = true;
                for (Loaded member : active) {
                    applied.add(new Applied(member.id(), member.name(), member.mode(), member.scope(), categoryId,
                            "applied", hits(member, pool).size(), List.copyOf(hits(member, pool))));
                }
            }
        }

        // 阶段二：生成回退沿用既有行为；白名单生效时禁用（生成的词条不可能命中白名单）。
        if (!whitelistApplied && generation != null) {
            generation.ensure(categoryId, pool, count);
        }

        // 阶段三：排除——命中即出池；池不足按 strict 语义处理。
        for (Loaded exclude : byMode(chain, "exclude")) {
            Set<String> hits = hits(exclude, pool);
            if (hits.isEmpty()) {
                applied.add(new Applied(exclude.id(), exclude.name(), exclude.mode(), exclude.scope(), categoryId,
                        "no-op", 0, List.of()));
                continue;
            }
            List<MuseMaterial> reduced = new ArrayList<>(pool);
            reduced.removeIf(item -> hits.contains(item.getId()));
            if (reduced.size() >= count) {
                pool = reduced;
                applied.add(new Applied(exclude.id(), exclude.name(), exclude.mode(), exclude.scope(), categoryId,
                        "applied", hits.size(), List.copyOf(hits)));
            } else if (exclude.strict()) {
                throw new IllegalArgumentException("排除偏好「" + exclude.name() + "」剔除 " + hits.size()
                        + " 条后仅剩 " + reduced.size() + " 条，不足 " + count + " 轮；请减少数量或放宽排除条件");
            } else {
                applied.add(new Applied(exclude.id(), exclude.name(), exclude.mode(), exclude.scope(), categoryId,
                        "ignored", hits.size(), List.copyOf(hits)));
                if (warnOnFallback) warnings.add("偏好「" + exclude.name() + "」因池不足已忽略（strict=false）");
            }
        }

        // 阶段四：权重叠乘后按 [weight.min, min(cap 链, weight.max)] 钳制；全部相等回落均匀快路径。
        boolean weighted = false;
        double[] weights = null;
        List<Loaded> weightPrefs = byMode(chain, "weight");
        if (!weightPrefs.isEmpty() && pool.size() > 1) {
            weights = new double[pool.size()];
            double capAll = weightMax;
            for (int index = 0; index < pool.size(); index++) weights[index] = 1.0;
            for (Loaded pref : weightPrefs) {
                Set<String> hits = hits(pref, pool);
                for (int index = 0; index < pool.size(); index++) {
                    weights[index] *= hits.contains(pool.get(index).getId()) ? pref.boost() : pref.decay();
                }
                capAll = Math.min(capAll, pref.cap());
                boolean differs = pref.boost() != 1.0 || pref.decay() != 1.0;
                applied.add(new Applied(pref.id(), pref.name(), pref.mode(), pref.scope(), categoryId,
                        differs ? "applied" : "no-op", hits.size(), List.copyOf(hits)));
            }
            boolean allEqual = true;
            for (int index = 0; index < pool.size(); index++) {
                weights[index] = Math.min(Math.max(weights[index], weightMin), Math.min(capAll, weightMax));
                if (weights[index] != weights[0]) allEqual = false;
            }
            weighted = !allEqual;
            if (!weighted) weights = null;
        } else if (!weightPrefs.isEmpty()) {
            // 单条候选池无须权重；照常登记生效记录。
            for (Loaded pref : weightPrefs) {
                applied.add(new Applied(pref.id(), pref.name(), pref.mode(), pref.scope(), categoryId, "no-op", 0, List.of()));
            }
        }
        return new Outcome(List.copyOf(pool), weighted, weights, List.copyOf(applied), List.copyOf(warnings),
                whitelistApplied);
    }

    /** 白名单 membership：intersect 组依次取交（缺省语义），再与 union 组求并；无 intersect 组时 union 组自成集合。 */
    private static List<MuseMaterial> applyWhitelist(List<MuseMaterial> pool, List<Loaded> active) {
        Set<String> membership = null;
        Set<String> unionSet = null;
        for (Loaded pref : active) {
            Set<String> hits = hits(pref, pool);
            if (pref.union()) {
                if (unionSet == null) unionSet = new LinkedHashSet<>(hits);
                else unionSet.addAll(hits);
            } else {
                if (membership == null) membership = new LinkedHashSet<>(hits);
                else membership.retainAll(hits);
            }
        }
        if (membership == null) membership = unionSet;
        else if (unionSet != null) membership.addAll(unionSet);
        if (membership == null || membership.isEmpty()) return List.of();
        Set<String> allowed = membership; // effectively-final 快照，供 lambda 引用
        List<MuseMaterial> result = new ArrayList<>(pool);
        result.removeIf(item -> !allowed.contains(item.getId()));
        return result;
    }

    /** selector 命中：entryIds 命中或含任一 include 标签，且不含任一 exclude 标签（排除优先）。 */
    private static Set<String> hits(Loaded pref, List<MuseMaterial> pool) {
        Set<String> result = new LinkedHashSet<>();
        for (MuseMaterial item : pool) {
            if (matches(pref, item)) result.add(item.getId());
        }
        return result;
    }

    private static boolean matches(Loaded pref, MuseMaterial item) {
        if (pref.tagExclude() != null && !pref.tagExclude().isEmpty() && containsAny(item.getTags(), pref.tagExclude())) {
            return false;
        }
        if (pref.entryIds() != null && pref.entryIds().contains(item.getId())) return true;
        return pref.tagInclude() != null && !pref.tagInclude().isEmpty() && containsAny(item.getTags(), pref.tagInclude());
    }

    /** 素材标签以逗号拼接存储；命中判定按完整标签等值比较，不做子串匹配。 */
    private static boolean containsAny(String joinedTags, List<String> candidates) {
        if (joinedTags == null || joinedTags.isBlank()) return false;
        Set<String> own = new LinkedHashSet<>();
        for (String tag : joinedTags.split(",")) own.add(tag.trim());
        for (String candidate : candidates) {
            if (own.contains(candidate)) return true;
        }
        return false;
    }

    private static List<Loaded> byMode(List<Loaded> chain, String mode) {
        List<Loaded> result = new ArrayList<>();
        for (Loaded pref : chain) if (pref.mode().equals(mode)) result.add(pref);
        return result;
    }

    private static List<Loaded> byStrict(List<Loaded> prefs, boolean strict) {
        List<Loaded> result = new ArrayList<>();
        for (Loaded pref : prefs) if (pref.strict() == strict) result.add(pref);
        return result;
    }

    private static String names(List<Loaded> prefs) {
        StringBuilder builder = new StringBuilder();
        for (Loaded pref : prefs) {
            if (builder.length() > 0) builder.append("、");
            builder.append('「').append(pref.name()).append('」');
        }
        return builder.toString();
    }
}
