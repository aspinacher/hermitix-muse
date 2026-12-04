package com.hermitix.muse.service;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.hermitix.muse.model.MuseCombo;
import com.hermitix.muse.model.MuseComboSlot;
import com.hermitix.muse.model.MuseMaterial;
import org.junit.jupiter.api.Test;

import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 三端 CLI S6 组合抽卡 oracle 向量夹具（设计 §4.2 前置条件 2 的组合通道延伸）：
 * 用服务端真实代码路径（{@link MuseService#comboTake}——在线 {@code drawCombo} 与本夹具共用同一
 * 包私有静态实现，反第二真源）生成 {@code evals/combo-draw-vectors.json}（≥1080 组向量，
 * 含失败向量族），供 muse-core Rust 移植（{@code offline/combo.rs::offline_combo_draw}）逐字节回放。
 *
 * <p>夹具字段派生公式（与 Rust 回放侧约定一致）：
 * <ul>
 *   <li>combo：{@code id=combo-vec}、{@code name=组合-<idx>}、{@code description} 奇偶交替（null / 说明串）、
 *       {@code status=ENABLED}；</li>
 *   <li>material：{@code name=n-<id>}、{@code summary=s-<id>}、{@code tags=t-<id>,shared}、{@code source=fixture}、
 *       {@code status=ENABLED}、{@code ownerUserId=""}；</li>
 *   <li>槽位：{@code slotIndex} 0 起、{@code name=槽-<slot>}、候选来源轮换（categoryId / entryIds /
 *       tagFilter include / exclude / 双侧）、{@code count=1..3}、池规模 1..40；</li>
 *   <li>标签：多数向量 {@code tagId=tagName}（V11 种子口径）；每第 7 个向量的一个标签改用 UUID 形态 id，
 *       守护 Rust 侧 {@code TagIndex} 名称→ID 映射（离线 tagFilter 按 ID 匹配）；</li>
 *   <li>失败向量（约 10%）：某槽位池规模 < 该槽 count，{@code expectedError} 登记 {@code comboTake}
 *       抛出的 IllegalArgumentException 原文（{@code OfflineError::SlotPoolTooSmall} 的 Display 逐字节一致）。</li>
 * </ul>
 *
 * <p>用法：默认模式重生并与已提交夹具逐字节比对；{@code -Dmusectl.evals.regenerate=true} 才写盘；
 * {@code -Dmusectl.evals.out=<path>} 覆盖输出路径（mvn 默认相对 server/ 的 {@code ../evals/}）。
 */
final class ComboDrawVectorOracleTest {

    private static final int VECTOR_COUNT = 1080;
    private static final long SEED_STRIDE = 0x9E3779B97F4A7C15L;
    private static final long[] EDGE_SEEDS = {0L, 1L, -1L, Long.MIN_VALUE, Long.MAX_VALUE};
    private static final ObjectMapper FIXTURE_JSON = new ObjectMapper();

    @Test
    void regeneratedVectorsMatchCommittedFixture() throws Exception {
        Path fixture = fixturePath();
        String regenerated = serializeVectors(buildVectors());
        if (Boolean.getBoolean("musectl.evals.regenerate")) {
            Files.createDirectories(fixture.getParent());
            Files.writeString(fixture, regenerated);
        }
        assertTrue(Files.exists(fixture),
                "evals 夹具不存在: " + fixture + "；先以 -Dmusectl.evals.regenerate=true 生成");
        String committed = Files.readString(fixture);
        assertEquals(committed, regenerated,
                "evals 夹具与当前服务端算法漂移（长度 " + committed.length() + " vs " + regenerated.length()
                        + "）；确认算法变更后以 -Dmusectl.evals.regenerate=true 重新生成并提交");
    }

    @Test
    void fixtureCoversSlotSourceAndFailureDimensions() throws Exception {
        List<Map<String, Object>> vectors = buildVectors();
        assertTrue(vectors.size() >= 1000, "向量数必须 ≥1000，实际 " + vectors.size());
        int failures = 0;
        int uuidTags = 0;
        int entrySlots = 0;
        int categorySlots = 0;
        int filterSlots = 0;
        int maxCount = 0;
        for (Map<String, Object> vector : vectors) {
            @SuppressWarnings("unchecked") Map<String, Object> expected = (Map<String, Object>) vector.get("expected");
            if (expected.containsKey("expectedError")) failures++;
            @SuppressWarnings("unchecked") Map<String, Object> combo = (Map<String, Object>) vector.get("combo");
            @SuppressWarnings("unchecked") List<Map<String, Object>> slots = (List<Map<String, Object>>) combo.get("slots");
            for (Map<String, Object> slot : slots) {
                maxCount = Math.max(maxCount, ((Number) slot.get("count")).intValue());
                if (slot.get("entryIds") != null) entrySlots++;
                else if (slot.get("tagFilter") != null) filterSlots++;
                else categorySlots++;
            }
            @SuppressWarnings("unchecked") List<Map<String, Object>> tags = (List<Map<String, Object>>) vector.get("tags");
            for (Map<String, Object> tag : tags) {
                if (!String.valueOf(tag.get("name")).equals(String.valueOf(tag.get("id")))) uuidTags++;
            }
        }
        assertTrue(failures >= 50, "失败向量族必须 ≥50，实际 " + failures);
        assertTrue(uuidTags > 0, "必须存在 UUID 形态标签 id（守护 TagIndex 名称→ID 映射）");
        assertTrue(entrySlots > 0 && categorySlots > 0 && filterSlots > 0, "三种槽位来源必须都覆盖");
        assertTrue(maxCount >= 3, "每槽张数必须覆盖到 3");
    }

    // ---- 向量构造 ----

    private static List<Map<String, Object>> buildVectors() {
        List<Map<String, Object>> vectors = new ArrayList<>();
        for (int index = 0; index < VECTOR_COUNT; index++) {
            vectors.add(buildVector(index));
        }
        return vectors;
    }

    private static Map<String, Object> buildVector(int index) {
        long seed = EDGE_SEEDS[index % EDGE_SEEDS.length];
        if (index >= EDGE_SEEDS.length) {
            seed = seed * SEED_STRIDE + index;
        }
        int slotCount = 1 + (index % 3);
        boolean described = index % 2 != 0;
        int count = 1 + (index / 3) % 3;
        // 失败向量：每第 10 个向量的最后一槽强制为 category 来源且池规模 = count-1（必然 PoolTooSmall）
        boolean failure = index % 10 == 7;
        int poolSize = failure ? Math.max(0, count - 1) : 3 + (index * 7) % 38;

        Map<String, List<MuseMaterial>> pools = new TreeMap<>();
        Map<String, String> tagIdsByName = new LinkedHashMap<>();
        List<Map<String, Object>> tagRows = new ArrayList<>();
        // 标签 id 形态：每第 7 个向量的组标签 grp 用确定性 UUID 形态 id（其余 id=name）——
        // include 过滤器固定打 grp，故 UUID 通道覆盖 Rust 侧 TagIndex 名称→ID 映射
        // 确定性 UUID 形态（nameUUIDFromBytes 按向量索引派生）——夹具必须逐字节可复现
        String uuidTagId = index % 7 == 3
                ? UUID.nameUUIDFromBytes(("combo-vec-grp-" + index).getBytes(java.nio.charset.StandardCharsets.UTF_8)).toString()
                : "grp";
        tagIdsByName.put("grp", uuidTagId);

        MuseCombo combo = new MuseCombo();
        combo.setId("combo-vec");
        combo.setName("组合-" + index);
        combo.setDescription(described ? "组合说明-" + index : null);
        combo.setStatus("ENABLED");

        List<MuseComboSlot> slots = new ArrayList<>();
        List<Map<String, Object>> slotRows = new ArrayList<>();
        for (int slot = 0; slot < slotCount; slot++) {
            // 每槽独立分类（ID 全局唯一，避免跨槽池复用导致词条 ID 碰撞）
            String category = "vec-cat-" + slot;
            // 失败向量：最后一槽强制 category 来源、池规模 = count-1（必然 PoolTooSmall）
            boolean designedFailureSlot = failure && slot == slotCount - 1;
            String source = designedFailureSlot ? "category" : SOURCE_CYCLE[(index + slot) % SOURCE_CYCLE.length];
            int desired = slot == slotCount - 1 ? count : 1 + (index / 7) % 3;
            // entry 来源池仅 ≤2 件（显式词条上限），count 相应封顶，避免非设计失败
            if ("entry".equals(source)) desired = Math.min(desired, 2);
            MuseComboSlot model = new MuseComboSlot();
            model.setSlotIndex(slot);
            model.setName("槽-" + slot);
            int size = designedFailureSlot ? Math.max(0, desired - 1) : poolSize;
            List<MuseMaterial> pool = pools.computeIfAbsent(category, key -> new ArrayList<>());
            for (int item = 0; item < size; item++) {
                String id = category + "-" + String.format("%05d", item);
                pool.add(fixtureMaterial(id));
                // putIfAbsent：UUID 形态映射（构造早期已 put）不得被默认 id=name 覆盖
                tagIdsByName.putIfAbsent("t-" + id, "t-" + id);
            }
            slotRows.add(slotRow(slot, source, category, pool, desired, tagIdsByName, model));
            slots.add(model);
        }
        // 标签字典行
        for (Map.Entry<String, String> entry : tagIdsByName.entrySet()) {
            Map<String, Object> row = new LinkedHashMap<>();
            row.put("id", entry.getValue());
            row.put("name", entry.getKey());
            tagRows.add(row);
        }
        // fixtureSlotPool 口径预收集槽位池（与 Rust 回放侧同一组装规则）
        Map<Integer, List<MuseMaterial>> slotPools = new LinkedHashMap<>();
        for (MuseComboSlot slot : slots) {
            slotPools.put(slot.getSlotIndex(), fixtureSlotPool(slot, pools, tagIdsByName));
        }

        Map<String, Object> expected = new LinkedHashMap<>();
        try {
            MuseService.ComboTakeResult take = MuseService.comboTake(seed, combo, slots, slotPools);
            List<Map<String, Object>> picked = new ArrayList<>();
            int cursor = 0;
            for (MuseComboSlot slot : slots) {
                Map<String, Object> row = new LinkedHashMap<>();
                row.put("slotIndex", slot.getSlotIndex());
                row.put("slotName", slot.getName());
                List<String> ids = new ArrayList<>();
                for (int item = 0; item < slot.getCount(); item++) {
                    ids.add(take.items().get(cursor++).getId());
                }
                row.put("ids", ids);
                picked.add(row);
            }
            expected.put("picked", picked);
            expected.put("snapshotJson", take.snapshotJson());
            expected.put("fingerprint", take.fingerprint());
            expected.put("categoryIds", take.categoryIds());
        } catch (IllegalArgumentException failureError) {
            expected.put("expectedError", failureError.getMessage());
        }

        Map<String, Object> vector = new LinkedHashMap<>();
        vector.put("name", "combo-" + String.format("%04d", index));
        vector.put("seed", seed);
        Map<String, Object> comboRow = new LinkedHashMap<>();
        comboRow.put("id", combo.getId());
        comboRow.put("name", combo.getName());
        comboRow.put("description", combo.getDescription());
        comboRow.put("status", combo.getStatus());
        comboRow.put("slots", slotRows);
        vector.put("combo", comboRow);
        Map<String, Object> poolsRow = new LinkedHashMap<>();
        for (Map.Entry<String, List<MuseMaterial>> entry : pools.entrySet()) {
            List<String> ids = new ArrayList<>();
            for (MuseMaterial material : entry.getValue()) ids.add(material.getId());
            poolsRow.put(entry.getKey(), ids);
        }
        vector.put("pools", poolsRow);
        vector.put("tags", tagRows);
        vector.put("expected", expected);
        return vector;
    }

    /** 候选来源轮换：category=整池；entry=显式词条（≤2）；include=组标签 grp（命中整池）；
     *  exclude=唯一条目标（剔 1）；both=grp include + 唯一条目标 exclude。 */
    private static final String[] SOURCE_CYCLE = {"category", "entry", "include", "exclude", "both"};

    /** 槽位定义 JSON 行 + 同步构建 MuseComboSlot 模型（存储态 JSON 口径：空侧省略键）。
     * 过滤器标签：include 固定打组标签 {@code grp}（命中整池，保证 count≤poolSize 可满足）；
     * exclude 打本槽首词条的唯一条目标（恰剔 1 件）；both = grp include + 唯一条目标 exclude。 */
    private static Map<String, Object> slotRow(int slotIndex, String source, String category,
                                               List<MuseMaterial> pool, int count,
                                               Map<String, String> tagIdsByName, MuseComboSlot model) {
        boolean filtered = "include".equals(source) || "exclude".equals(source) || "both".equals(source);
        boolean entrySource = "entry".equals(source);
        model.setCategoryId(filtered || "category".equals(source) ? category : null);
        Map<String, Object> row = new LinkedHashMap<>();
        row.put("slotIndex", slotIndex);
        row.put("name", "槽-" + slotIndex);
        row.put("categoryId", model.getCategoryId());
        if (filtered) {
            String includeTag = "grp";
            String excludeTag = pool.isEmpty() ? "grp" : "t-" + pool.get(0).getId();
            Map<String, List<String>> filter = new LinkedHashMap<>();
            if ("include".equals(source) || "both".equals(source)) {
                filter.put("include", List.of(tagIdsByName.getOrDefault(includeTag, includeTag)));
            }
            if ("exclude".equals(source) || "both".equals(source)) {
                filter.put("exclude", List.of(tagIdsByName.getOrDefault(excludeTag, excludeTag)));
            }
            String filterJson = writeJson(filter);
            model.setTagFilterJson(filterJson);
            row.put("tagFilter", readJson(filterJson));
        } else {
            row.put("tagFilter", null);
            model.setTagFilterJson(null);
        }
        if (entrySource && !pool.isEmpty()) {
            List<String> entryIds = new ArrayList<>();
            for (int item = 0; item < Math.min(2, pool.size()); item++) entryIds.add(pool.get(item).getId());
            String entryJson = writeJson(entryIds);
            model.setEntryIdsJson(entryJson);
            row.put("entryIds", readJson(entryJson));
        } else {
            row.put("entryIds", null);
            model.setEntryIdsJson(null);
        }
        model.setCount(count);
        row.put("count", count);
        return row;
    }

    /**
     * 夹具侧槽位池组装（镜像服务端 {@code buildSlotPool} 的无库口径，与 Rust
     * {@code offline/combo.rs::build_slot_pool} 同一规则）：
     * entryIds 显式词条（全局索引、按分类 ID 字典序取先）优先；否则 categoryId 池；
     * 再按 tagFilter include 保留 / exclude 剔除（按标签 **ID** 匹配，名称→ID 走 tagIdsByName）。
     */
    private static List<MuseMaterial> fixtureSlotPool(MuseComboSlot slot, Map<String, List<MuseMaterial>> pools,
                                                     Map<String, String> tagIdsByName) {
        List<MuseMaterial> pool = new ArrayList<>();
        List<String> entryIds = slot.getEntryIdsJson() == null ? List.of() : readJsonList(slot.getEntryIdsJson());
        if (!entryIds.isEmpty()) {
            Map<String, MuseMaterial> index = new LinkedHashMap<>();
            for (Map.Entry<String, List<MuseMaterial>> entry : new TreeMap<>(pools).entrySet()) {
                for (MuseMaterial material : entry.getValue()) index.putIfAbsent(material.getId(), material);
            }
            for (String id : entryIds) {
                MuseMaterial material = index.get(id);
                if (material != null) pool.add(material);
            }
        } else if (slot.getCategoryId() != null && !slot.getCategoryId().isBlank()) {
            pool.addAll(pools.getOrDefault(slot.getCategoryId(), List.of()));
        }
        if (slot.getTagFilterJson() != null) {
            @SuppressWarnings("unchecked") Map<String, List<String>> filter =
                    (Map<String, List<String>>) readJson(slot.getTagFilterJson());
            List<String> include = filter.getOrDefault("include", List.of());
            List<String> exclude = filter.getOrDefault("exclude", List.of());
            if (!include.isEmpty()) {
                Set<String> wanted = Set.copyOf(include);
                pool.removeIf(item -> !containsAnyTagId(item, wanted, tagIdsByName));
            }
            if (!exclude.isEmpty()) {
                Set<String> unwanted = Set.copyOf(exclude);
                pool.removeIf(item -> containsAnyTagId(item, unwanted, tagIdsByName));
            }
        }
        return pool;
    }

    private static boolean containsAnyTagId(MuseMaterial material, Set<String> ids, Map<String, String> tagIdsByName) {
        for (String raw : material.getTags().split(",")) {
            String name = raw.trim();
            String id = tagIdsByName.getOrDefault(name, name);
            if (ids.contains(id)) return true;
        }
        return false;
    }

    private static MuseMaterial fixtureMaterial(String id) {
        MuseMaterial material = new MuseMaterial();
        material.setId(id);
        material.setName("n-" + id);
        material.setSummary("s-" + id);
        material.setTags("t-" + id + ",grp");
        material.setSource("fixture");
        material.setStatus("ENABLED");
        material.setOwnerUserId("");
        return material;
    }

    // ---- JSON 辅助 ----

    private static String writeJson(Object value) {
        try { return FIXTURE_JSON.writeValueAsString(value); }
        catch (Exception failure) { throw new IllegalStateException("夹具序列化失败", failure); }
    }

    private static Object readJson(String value) {
        try { return FIXTURE_JSON.readValue(value, new TypeReference<Object>() { }); }
        catch (Exception failure) { throw new IllegalStateException("夹具解析失败", failure); }
    }

    @SuppressWarnings("unchecked")
    private static List<String> readJsonList(String value) {
        return (List<String>) readJson(value);
    }

    private static String serializeVectors(List<Map<String, Object>> vectors) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("version", 1);
        payload.put("algorithm", "java-random-c1");
        payload.put("vectorCount", vectors.size());
        payload.put("comboFields", "id=combo-vec;name=组合-<idx>;description=null|组合说明-<idx>(奇偶交替);status=ENABLED");
        payload.put("materialFields", "name=n-<id>;summary=s-<id>;tags=t-<id>,shared;source=fixture;status=ENABLED;ownerUserId=''");
        payload.put("vectors", vectors);
        return writeJson(payload);
    }

    private static Path fixturePath() {
        String override = System.getProperty("musectl.evals.out");
        Path base = Paths.get(override != null ? override : "../evals/combo-draw-vectors.json");
        return base.toAbsolutePath().normalize();
    }
}
