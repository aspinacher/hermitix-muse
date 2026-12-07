package com.hermitix.muse.service;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;
import org.junit.jupiter.api.Test;

import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 三端 CLI S3/S4 离线抽卡 oracle 向量夹具（设计 §4.2 前置条件 2）：
 * 用服务端真实代码路径（{@link MuseDrawSampler#uniformTake} + {@link MuseService#catalogFingerprint}；
 * S4 追加 {@link MusePreferenceResolver#resolve} + {@link MuseDrawSampler#weightedSample} +
 * {@link MuseService#chainFor} + {@link MuseDrawSampler#preferenceAwareFingerprint} +
 * {@link MusePreferenceAdmin#weightClamps}）生成两组 ≥1000 向量：
 * <ul>
 *   <li>{@code evals/draw-vectors.json}——均匀路径 java-random-v1；</li>
 *   <li>{@code evals/preference-draw-vectors.json}——偏好链路径 java-random-v1/-w1
 *       （白名单/排除/权重/混合/全等回落/严格失败族），供 muse-core Rust 移植逐字节回放。</li>
 * </ul>
 *
 * <p>夹具字段派生公式（与 Rust 回放侧约定一致，派生值仅进测试夹具）：
 * <ul>
 *   <li>name = {@code n-<id>}；summary = {@code s-<id>}；tags = {@code t-<id>,shared}；source = {@code fixture}；</li>
 *   <li>sourceUrl / personality / background / abilities / habits / relations 恒 null（null 摘要路径）；</li>
 *   <li>appearance = {@code a-<id>}、background 同规则仅当池序号 % 5 == 0（非 null 分支）；</li>
 *   <li>updatedAt 固定 {@code 2026-01-01T00:00:01}。</li>
 *   <li>偏好 raw 输入（selector/params/priority/createdAt）原样进向量，权重钳制由 Rust 侧
 *       以同一 {@link MusePreferenceAdmin#weightClamps} 口径应用（服务端生成侧同样调用）；</li>
 *   <li>settings 固定 {@code weightMin=0.1, weightMax=10.0, capMax=100.0}（现网口径），warnOnFallback 交替。</li>
 * </ul>
 *
 * <p>用法：默认模式重生并与已提交夹具逐字节比对；{@code -Dmusectl.evals.regenerate=true} 才写盘
 * （新增维度后手工再生成）；{@code -Dmusectl.evals.out=<path>} 覆盖输出路径（mvn 默认相对 server/ 的 {@code ../evals/}）。
 */
final class DrawVectorOracleTest {

    private static final int VECTOR_COUNT = 1080;
    private static final long SEED_STRIDE = 0x9E3779B97F4A7C15L;
    private static final LocalDateTime FIXTURE_UPDATED_AT = LocalDateTime.parse("2026-01-01T00:00:01");
    /** 偏好夹具固定 settings（现网口径：preference.weight.min=100/max=10000/cap.max=100000 的千分比换算）。 */
    private static final double PREF_WEIGHT_MIN = 0.1;
    private static final double PREF_WEIGHT_MAX = 10.0;
    private static final double PREF_CAP_MAX = 100.0;
    /** createdAt 阶梯（含零秒省略形态，守护 Rust 侧定宽规范化比较）。 */
    private static final String[] CREATED_AT_LADDER = {
            "2026-01-01T00:00:00", "2026-03-05T08:30", "2026-03-05T08:30:09", "2025-12-31T23:59:59",
    };
    private static final int[] PRIORITY_LADDER = {-1, 0, 2, 5};

    @Test
    void regeneratedVectorsMatchCommittedFixture() throws Exception {
        Path fixture = fixturePath();
        String regenerated = serializeVectors(buildVectors());
        if (Boolean.getBoolean("musectl.evals.regenerate")) {
            Files.createDirectories(fixture.getParent());
            Files.writeString(fixture, regenerated);
        }
        assertTrue(Files.exists(fixture), "evals 夹具不存在: " + fixture + "；先以 -Dmusectl.evals.regenerate=true 生成");
        String committed = Files.readString(fixture);
        assertTrue(committed.equals(regenerated),
                "evals 夹具与当前服务端算法漂移（长度 " + committed.length() + " vs " + regenerated.length()
                        + "）；确认算法变更后以 -Dmusectl.evals.regenerate=true 重新生成并提交");
    }

    @Test
    void fixtureCoversSeedPoolAndCountDimensions() throws Exception {
        List<Map<String, Object>> vectors = buildVectors();
        assertTrue(vectors.size() >= 1000, "向量数必须 ≥1000，实际 " + vectors.size());
        List<Long> seeds = new ArrayList<>();
        int minPool = Integer.MAX_VALUE;
        int maxPool = 0;
        int minCount = Integer.MAX_VALUE;
        int maxCount = 0;
        int maxCategories = 0;
        for (Map<String, Object> vector : vectors) {
            seeds.add(((Number) vector.get("seed")).longValue());
            minCount = Math.min(minCount, ((Number) vector.get("count")).intValue());
            maxCount = Math.max(maxCount, ((Number) vector.get("count")).intValue());
            @SuppressWarnings("unchecked")
            List<Map<String, Object>> categories = (List<Map<String, Object>>) vector.get("categories");
            maxCategories = Math.max(maxCategories, categories.size());
            for (Map<String, Object> category : categories) {
                @SuppressWarnings("unchecked")
                List<String> pool = (List<String>) category.get("pool");
                minPool = Math.min(minPool, pool.size());
                maxPool = Math.max(maxPool, pool.size());
            }
        }
        assertTrue(seeds.stream().distinct().count() >= 1000, "种子必须基本不重复，实际 " + seeds.stream().distinct().count());
        assertTrue(minPool >= 1 && maxPool >= 1000, "池规模须覆盖 1~1000，实际 " + minPool + "~" + maxPool);
        assertTrue(minCount == 1 && maxCount == 5, "count 须覆盖 1~5，实际 " + minCount + "~" + maxCount);
        assertTrue(maxCategories == 3, "分类数须覆盖到 3，实际 " + maxCategories);
        for (long edge : new long[]{0L, 1L, -1L, Long.MIN_VALUE, Long.MAX_VALUE}) {
            assertTrue(seeds.contains(edge), "边界种子缺失: " + edge);
        }
    }

    /** 构造全部向量：确定性（无墙钟、无真随机源），重生结果稳定才能守护夹具。 */
    private static List<Map<String, Object>> buildVectors() {
        List<Map<String, Object>> vectors = new ArrayList<>(VECTOR_COUNT);
        for (int index = 0; index < VECTOR_COUNT; index++) {
            long seed = index < 5 ? new long[]{0L, 1L, -1L, Long.MIN_VALUE, Long.MAX_VALUE}[index]
                    : (long) (index + 1) * SEED_STRIDE;
            int categoryCount = 1 + index % 3;
            int count = 1 + index % 5;
            List<MuseCategory> categories = new ArrayList<>(categoryCount);
            Map<String, List<MuseMaterial>> sortedPools = new LinkedHashMap<>();
            List<Map<String, Object>> vectorCategories = new ArrayList<>(categoryCount);
            // 与服务端 draw() 一致：一个 Random 实例按分类顺序逐类消费随机流。
            Random shared = new Random(seed);
            for (int position = 0; position < categoryCount; position++) {
                String categoryId = "vec-cat-" + position;
                MuseCategory category = new MuseCategory(categoryId, "向量分类" + position, "", "", "", position, true, "fiction");
                categories.add(category);
                int poolSize = poolSizeFor(index, position, count);
                List<MuseMaterial> pool = fixturePool(categoryId, poolSize, index);
                pool.sort((a, b) -> a.getId().compareTo(b.getId()));
                List<MuseMaterial> selected = MuseDrawSampler.uniformTake(category, pool, shared, count);
                sortedPools.put(categoryId, pool);
                Map<String, Object> vectorCategory = new LinkedHashMap<>();
                vectorCategory.put("id", categoryId);
                vectorCategory.put("label", "向量分类" + position);
                vectorCategory.put("pool", ids(pool));
                vectorCategory.put("expected", ids(selected));
                vectorCategories.add(vectorCategory);
            }
            Map<String, Object> vector = new LinkedHashMap<>();
            vector.put("seed", seed);
            vector.put("count", count);
            vector.put("categories", vectorCategories);
            vector.put("expectedFingerprint", MuseService.catalogFingerprint(categories, sortedPools));
            vectors.add(vector);
        }
        return vectors;
    }

    /** 池规模阶梯：覆盖小池（=count 边界）到千级大池；大池稀疏出现以控制夹具体积。 */
    private static int poolSizeFor(int index, int position, int count) {
        if (index % 97 == 0) return 1000;
        if (index % 30 == 0) return 500;
        int[] ladder = {count, count + 1, 5, 20, 50, 100, 200};
        int size = ladder[(index + position) % ladder.length];
        return Math.max(size, count);
    }

    /** 夹具词条：字段按类文档公式从 ID 派生；输入顺序经本地 Random 打乱以考验排序确定性。 */
    private static List<MuseMaterial> fixturePool(String categoryId, int size, int index) {
        List<MuseMaterial> pool = new ArrayList<>(size);
        for (int position = 0; position < size; position++) {
            String id = String.format("vec-%s-%05d", categoryId.substring(categoryId.length() - 1), position);
            MuseMaterial material = new MuseMaterial();
            material.setId(id);
            material.setCategory(categoryId);
            material.setName("n-" + id);
            material.setSummary("s-" + id);
            material.setSource("fixture");
            material.setTags("t-" + id + ",shared");
            material.setUpdatedAt(FIXTURE_UPDATED_AT);
            if (position % 5 == 0) {
                material.setAppearance("a-" + id);
                material.setBackground("b-" + id);
            }
            pool.add(material);
        }
        java.util.Collections.shuffle(pool, new Random(index * 31L + 7L));
        return pool;
    }

    private static List<String> ids(List<MuseMaterial> materials) {
        List<String> result = new ArrayList<>(materials.size());
        for (MuseMaterial material : materials) result.add(material.getId());
        return result;
    }

    private static String serializeVectors(List<Map<String, Object>> vectors) throws Exception {
        Map<String, Object> document = new LinkedHashMap<>();
        document.put("version", 1);
        document.put("algorithm", "java-random-v1");
        document.put("vectorCount", vectors.size());
        document.put("materialFields", "name=n-<id>;summary=s-<id>;tags=t-<id>,shared;source=fixture;"
                + "appearance=a-<id>,background=b-<id> only when poolIndex%5==0 else null;"
                + "sourceUrl/personality/background/abilities/habits/relations=null otherwise;updatedAt=2026-01-01T00:00:01");
        document.put("vectors", vectors);
        return new ObjectMapper().writeValueAsString(document) + "\n";
    }

    private static Path fixturePath() {
        String override = System.getProperty("musectl.evals.out");
        if (override != null && !override.isBlank()) return Paths.get(override);
        Path serverRelative = Paths.get("..", "evals", "draw-vectors.json");
        Path moduleRelative = Paths.get("evals", "draw-vectors.json");
        if (Files.isDirectory(moduleRelative.getParent())) return moduleRelative;
        return serverRelative;
    }

    // ---- S4 偏好向量族（evals/preference-draw-vectors.json） ----

    @Test
    void regeneratedPreferenceVectorsMatchCommittedFixture() throws Exception {
        Path fixture = preferenceFixturePath();
        String regenerated = serializePreferenceVectors(buildPreferenceVectors());
        if (Boolean.getBoolean("musectl.evals.regenerate")) {
            Files.createDirectories(fixture.getParent());
            Files.writeString(fixture, regenerated);
        }
        assertTrue(Files.exists(fixture), "偏好 evals 夹具不存在: " + fixture + "；先以 -Dmusectl.evals.regenerate=true 生成");
        String committed = Files.readString(fixture);
        assertTrue(committed.equals(regenerated),
                "偏好夹具与当前服务端算法漂移（长度 " + committed.length() + " vs " + regenerated.length()
                        + "）；确认算法变更后以 -Dmusectl.evals.regenerate=true 重新生成并提交");
    }

    @Test
    void preferenceFixtureCoversDimensions() {
        List<Map<String, Object>> vectors = buildPreferenceVectors();
        assertTrue(vectors.size() >= 1000, "偏好向量数必须 ≥1000，实际 " + vectors.size());
        long weighted = 0;
        long uniform = 0;
        long whitelistErrors = 0;
        long excludeErrors = 0;
        java.util.Set<String> effects = new java.util.HashSet<>();
        java.util.Set<Integer> priorities = new java.util.HashSet<>();
        boolean categoryScope = false;
        boolean quoteEscapeName = false;
        int minCount = Integer.MAX_VALUE;
        int maxCount = 0;
        for (Map<String, Object> vector : vectors) {
            minCount = Math.min(minCount, ((Number) vector.get("count")).intValue());
            maxCount = Math.max(maxCount, ((Number) vector.get("count")).intValue());
            @SuppressWarnings("unchecked")
            List<Map<String, Object>> prefs = (List<Map<String, Object>>) vector.get("prefs");
            for (Map<String, Object> pref : prefs) {
                priorities.add(((Number) pref.get("priority")).intValue());
                if ("category".equals(pref.get("scope"))) categoryScope = true;
                if (((String) pref.get("name")).contains("\"")) quoteEscapeName = true;
            }
            Object error = vector.get("expectedError");
            if (error == null) {
                if ("java-random-w1".equals(vector.get("expectedAlgorithm"))) weighted++;
                else uniform++;
                @SuppressWarnings("unchecked")
                List<Map<String, Object>> applied = (List<Map<String, Object>>) vector.get("expectedApplied");
                for (Map<String, Object> record : applied) effects.add((String) record.get("effect"));
            } else {
                @SuppressWarnings("unchecked")
                Map<String, Object> errorMap = (Map<String, Object>) error;
                switch ((String) errorMap.get("type")) {
                    case "WhitelistTooSmall" -> whitelistErrors++;
                    case "ExcludeTooSmall" -> excludeErrors++;
                    default -> { }
                }
            }
        }
        assertTrue(weighted > 0 && uniform > 0, "须同时覆盖加权与均匀回落，实际 w=" + weighted + " v=" + uniform);
        assertTrue(whitelistErrors > 0, "须覆盖白名单严格失败向量");
        assertTrue(excludeErrors > 0, "须覆盖排除严格失败向量");
        assertTrue(effects.containsAll(java.util.Set.of("applied", "ignored", "no-op")),
                "effect 须覆盖 applied/ignored/no-op，实际 " + effects);
        assertTrue(priorities.size() >= 3, "priority 维度覆盖不足，实际 " + priorities);
        assertTrue(categoryScope, "须覆盖分类级偏好（链排序）");
        assertTrue(quoteEscapeName, "须覆盖含引号偏好名（Jackson 转义守护）");
        assertTrue(minCount == 1 && maxCount == 5, "count 须覆盖 1~5，实际 " + minCount + "~" + maxCount);
    }

    private static long seedFor(int index) {
        return index < 5 ? new long[]{0L, 1L, -1L, Long.MIN_VALUE, Long.MAX_VALUE}[index]
                : (long) (index + 1) * SEED_STRIDE;
    }

    /** 构造偏好向量：池先建并排序，raw 偏好可从池派生 entryIds；随后按服务端 draw 同序生成。 */
    private static List<Map<String, Object>> buildPreferenceVectors() {
        List<Map<String, Object>> vectors = new ArrayList<>(VECTOR_COUNT);
        for (int index = 0; index < VECTOR_COUNT; index++) vectors.add(buildPreferenceVector(index));
        return vectors;
    }

    private static Map<String, Object> buildPreferenceVector(int index) {
        long seed = seedFor(index);
        int categoryCount = 1 + index % 3;
        int count = 1 + index % 5;
        boolean warnOnFallback = index % 2 == 0;

        List<MuseCategory> categories = new ArrayList<>(categoryCount);
        List<List<MuseMaterial>> sortedPools = new ArrayList<>(categoryCount);
        for (int position = 0; position < categoryCount; position++) {
            String categoryId = "vec-cat-" + position;
            categories.add(new MuseCategory(categoryId, "向量分类" + position, "", "", "", position, true, "fiction"));
            List<MuseMaterial> pool = fixturePool(categoryId, poolSizeFor(index, position, count), index);
            pool.sort((a, b) -> a.getId().compareTo(b.getId()));
            sortedPools.add(pool);
        }

        List<Map<String, Object>> rawPrefs = rawPrefsFor(index, sortedPools.get(0), count);
        List<MusePreferenceResolver.Loaded> loaded = new ArrayList<>();
        for (Map<String, Object> raw : rawPrefs) loaded.add(loadedFrom(raw));

        // 与服务端 draw() 一致：一个 Random 实例按分类顺序逐类消费随机流。
        Random shared = new Random(seed);
        Map<String, List<MuseMaterial>> fingerprintPools = new LinkedHashMap<>();
        List<Map<String, Object>> appliedAll = new ArrayList<>();
        List<Map<String, Object>> vectorCategories = new ArrayList<>(categoryCount);
        Map<String, Object> expectedError = null;
        boolean anyWeighted = false;
        for (int position = 0; position < categoryCount; position++) {
            String categoryId = "vec-cat-" + position;
            List<MuseMaterial> pool = sortedPools.get(position);
            MuseCategory category = categories.get(position);
            List<MusePreferenceResolver.Loaded> chain = MuseService.chainFor(loaded, categoryId);
            // 先登记池（含失败分类本身）：失败向量必须携带 resolve 前的池快照，否则回放侧无从复现失败。
            Map<String, Object> vectorCategory = new LinkedHashMap<>();
            vectorCategory.put("id", categoryId);
            vectorCategory.put("label", "向量分类" + position);
            vectorCategory.put("pool", ids(pool));
            vectorCategories.add(vectorCategory);
            MusePreferenceResolver.Outcome outcome;
            List<MuseMaterial> selected;
            try {
                outcome = MusePreferenceResolver.resolve(categoryId, pool, chain, count,
                        PREF_WEIGHT_MIN, PREF_WEIGHT_MAX, warnOnFallback, null);
                selected = outcome.weighted()
                        ? MuseDrawSampler.weightedSample(outcome.pool(), outcome.weights(), count, shared)
                        : MuseDrawSampler.uniformTake(category, outcome.pool(), shared, count);
            } catch (IllegalArgumentException failure) {
                expectedError = new LinkedHashMap<>();
                expectedError.put("type", errorTypeOf(failure.getMessage()));
                expectedError.put("message", failure.getMessage());
                break;
            }
            if (outcome.weighted()) anyWeighted = true;
            fingerprintPools.put(categoryId, outcome.pool());
            for (MusePreferenceResolver.Applied applied : outcome.applied()) appliedAll.add(MuseService.appliedMap(applied));
            vectorCategory.put("expected", ids(selected));
        }

        Map<String, Object> vector = new LinkedHashMap<>();
        vector.put("seed", seed);
        vector.put("count", count);
        vector.put("settings", settingsMap(warnOnFallback));
        vector.put("prefs", rawPrefs);
        vector.put("categories", vectorCategories);
        if (expectedError != null) {
            vector.put("expectedError", expectedError);
        } else {
            vector.put("expectedAlgorithm", anyWeighted ? "java-random-w1" : "java-random-v1");
            vector.put("expectedFingerprint", anyWeighted
                    ? MuseDrawSampler.preferenceAwareFingerprint(categories, fingerprintPools, appliedAll)
                    : MuseService.catalogFingerprint(categories, fingerprintPools));
            vector.put("expectedApplied", appliedAll);
        }
        return vector;
    }

    private static Map<String, Object> settingsMap(boolean warnOnFallback) {
        Map<String, Object> settings = new LinkedHashMap<>();
        settings.put("weightMin", PREF_WEIGHT_MIN);
        settings.put("weightMax", PREF_WEIGHT_MAX);
        settings.put("capMax", PREF_CAP_MAX);
        settings.put("warnOnFallback", warnOnFallback);
        return settings;
    }

    private static String errorTypeOf(String message) {
        if (message.startsWith("白名单偏好命中词条仅")) return "WhitelistTooSmall";
        if (message.startsWith("排除偏好「")) return "ExcludeTooSmall";
        if (message.startsWith("分类「")) return "PoolTooSmall";
        return "IllegalArgument";
    }

    /** 偏好形态矩阵（12 态 × 维度交错）：覆盖白名单/排除/权重/混合/回落/失败族与链排序。 */
    private static List<Map<String, Object>> rawPrefsFor(int index, List<MuseMaterial> firstPool, int count) {
        int shape = index % 12;
        String createdAt = CREATED_AT_LADDER[(index / 12) % CREATED_AT_LADDER.length];
        int priority = PRIORITY_LADDER[(index / 12) % PRIORITY_LADDER.length];
        int categoryCount = 1 + index % 3;
        List<Map<String, Object>> prefs = new ArrayList<>();
        switch (shape) {
            case 0 -> { } // 无偏好 ⇒ 均匀回落
            case 1 -> { // 白名单（标签全命中）strict ⇒ applied
                prefs.add(rawPref("w-shared", "白名单-全命中", "global", null, "whitelist",
                        selector(null, List.of("shared"), null), params(true, null, null, null, null),
                        priority, createdAt));
                if (categoryCount > 1 && (index / 12) % 3 == 0) { // 混入分类级白名单（chainFor 排序守护）
                    prefs.add(rawPref("w-cat", "白名单-分类级", "category", "vec-cat-0", "whitelist",
                            selector(null, List.of("shared"), null), params(true, null, null, null, null),
                            priority - 1, createdAtOlder(createdAt)));
                }
            }
            case 2 -> // 白名单 entryIds（每 4 号）strict ⇒ 大池 applied / 小池 WhitelistTooSmall
                    prefs.add(rawPref("w-entries", "白名单-词条", "global", null, "whitelist",
                            selector(everyNthId(firstPool, 4), null, null), params(true, null, null, null, null),
                            priority, createdAt));
            case 3 -> { // 双白名单 union（奇偶位并集 = 全池）⇒ applied
                prefs.add(rawPref("w-even", "白名单-偶位", "global", null, "whitelist",
                        selector(everyNthId(firstPool, 2), null, null), params(true, "union", null, null, null),
                        priority, createdAt));
                prefs.add(rawPref("w-odd", "白名单-奇位", "global", null, "whitelist",
                        selector(everyNthId(firstPool, 2, 1), null, null), params(true, "union", null, null, null),
                        priority - 1, createdAtOlder(createdAt)));
            }
            case 4 -> // 白名单非 strict 空命中 ⇒ ignored（回落全池 + warning）
                    prefs.add(rawPref("w-miss", "白名单-空命中", "global", null, "whitelist",
                            selector(null, List.of("no-such-tag"), null), params(false, null, null, null, null),
                            priority, createdAt));
            case 5 -> // 白名单 strict 空命中 ⇒ WhitelistTooSmall（恒失败族）
                    prefs.add(rawPref("w-miss-strict", "白名单-严格空命中", "global", null, "whitelist",
                            selector(null, List.of("no-such-tag"), null), params(true, null, null, null, null),
                            priority, createdAt));
            case 6 -> // 排除全命中非 strict ⇒ ignored（回落全池 + warning）
                    prefs.add(rawPref("x-all", "排除-全命中", "global", null, "exclude",
                            selector(null, List.of("shared"), null), params(false, null, null, null, null),
                            priority, createdAt));
            case 7 -> // 排除单词条 strict ⇒ 大池 applied / 小池 ExcludeTooSmall
                    prefs.add(rawPref("x-one", "排除-单词条", "global", null, "exclude",
                            selector(List.of(firstPool.get(0).getId()), null, null), params(true, null, null, null, null),
                            priority, createdAt));
            case 8 -> { // 权重（标签全命中）boost/decay/cap ⇒ 加权
                prefs.add(rawPref("m-hot", "权重-热度\"甲\\乙", "global", null, "weight",
                        selector(null, List.of("shared"), null),
                        params(null, null, 2.5, 0.4, 1.8), priority, createdAt));
                if (categoryCount > 1 && (index / 12) % 2 == 0) { // 混入分类级权重（链排序 + 叠乘守护）
                    prefs.add(rawPref("m-cat", "权重-分类级", "category", "vec-cat-0", "weight",
                            selector(null, List.of("shared"), null),
                            params(null, null, 1.5, 0.8, null), priority + 1, createdAtOlder(createdAt)));
                }
            }
            case 9 -> // 权重全等（boost=decay=1）⇒ 回落均匀 + no-op 记录
                    prefs.add(rawPref("m-flat", "权重-无区分", "global", null, "weight",
                            selector(null, List.of("shared"), null),
                            params(null, null, 1.0, 1.0, null), priority, createdAt));
            case 10 -> { // 白名单 80% strict + 权重叠乘（白名单后加权）
                prefs.add(rawPref("w-most", "白名单-多数", "global", null, "whitelist",
                        selector(everyNthId(firstPool, 5, 0, false), null, null), params(true, null, null, null, null),
                        priority, createdAt));
                prefs.add(rawPref("m-hot2", "权重-加热", "global", null, "weight",
                        selector(null, List.of("shared"), null),
                        params(null, null, 3.0, 0.3, 2.0), priority - 1, createdAtOlder(createdAt)));
            }
            case 11 -> { // 排除每 5 号非 strict + 权重每 3 号（混合忽略/生效）
                prefs.add(rawPref("x-sparse", "排除-稀疏", "global", null, "exclude",
                        selector(everyNthId(firstPool, 5), null, null), params(false, null, null, null, null),
                        priority, createdAt));
                prefs.add(rawPref("m-entries", "权重-词条", "global", null, "weight",
                        selector(everyNthId(firstPool, 3), null, null),
                        params(null, null, 4.0, 0.2, 1.5), priority - 1, createdAtOlder(createdAt)));
            }
            default -> throw new IllegalStateException("未覆盖的偏好形态: " + shape);
        }
        return prefs;
    }

    private static Map<String, Object> selector(List<String> entryIds, List<String> include, List<String> exclude) {
        Map<String, Object> selector = new LinkedHashMap<>();
        selector.put("entryIds", entryIds);
        Map<String, Object> tagRule = null;
        if (include != null || exclude != null) {
            tagRule = new LinkedHashMap<>();
            tagRule.put("include", include);
            tagRule.put("exclude", exclude);
        }
        selector.put("tagRule", tagRule);
        return selector;
    }

    private static Map<String, Object> params(Boolean strict, String combine, Double boost, Double decay, Double cap) {
        Map<String, Object> params = new LinkedHashMap<>();
        params.put("strict", strict);
        params.put("combine", combine);
        params.put("boost", boost);
        params.put("decay", decay);
        params.put("cap", cap);
        return params;
    }

    private static Map<String, Object> rawPref(String id, String name, String scope, String category, String mode,
                                               Map<String, Object> selector, Map<String, Object> params,
                                               int priority, String createdAt) {
        Map<String, Object> raw = new LinkedHashMap<>();
        raw.put("id", id);
        raw.put("name", name);
        raw.put("purposeId", "*");
        raw.put("scope", scope);
        raw.put("category", category);
        raw.put("mode", mode);
        raw.put("selector", selector);
        raw.put("params", params);
        raw.put("priority", priority);
        raw.put("createdAt", createdAt);
        return raw;
    }

    /** raw → Loaded（权重钳制走服务端共用 {@link MusePreferenceAdmin#weightClamps}，与 parsePreference 同口径）。 */
    private static MusePreferenceResolver.Loaded loadedFrom(Map<String, Object> raw) {
        @SuppressWarnings("unchecked")
        Map<String, Object> selector = (Map<String, Object>) raw.get("selector");
        @SuppressWarnings("unchecked")
        Map<String, Object> params = (Map<String, Object>) raw.get("params");
        @SuppressWarnings("unchecked")
        Map<String, Object> tagRule = selector.get("tagRule") == null ? null
                : (Map<String, Object>) selector.get("tagRule");
        java.util.Set<String> entryIds = new java.util.LinkedHashSet<>();
        if (selector.get("entryIds") != null) {
            @SuppressWarnings("unchecked")
            List<String> ids = (List<String>) selector.get("entryIds");
            entryIds.addAll(ids);
        }
        List<String> tagInclude = tagRule == null || tagRule.get("include") == null ? List.of()
                : (List<String>) tagRule.get("include");
        List<String> tagExclude = tagRule == null || tagRule.get("exclude") == null ? List.of()
                : (List<String>) tagRule.get("exclude");
        Double boost = params.get("boost") == null ? null : ((Number) params.get("boost")).doubleValue();
        Double decay = params.get("decay") == null ? null : ((Number) params.get("decay")).doubleValue();
        Double cap = params.get("cap") == null ? null : ((Number) params.get("cap")).doubleValue();
        boolean strict = params.get("strict") == null || (Boolean) params.get("strict");
        boolean union = "union".equals(params.get("combine"));
        MusePreferenceAdmin.WeightClamps clamps = MusePreferenceAdmin.weightClamps(
                boost == null ? 1.0 : boost, decay == null ? 1.0 : decay,
                cap == null ? PREF_CAP_MAX : cap, PREF_WEIGHT_MIN, PREF_WEIGHT_MAX, PREF_CAP_MAX);
        return new MusePreferenceResolver.Loaded(
                (String) raw.get("id"), (String) raw.get("name"), (String) raw.get("purposeId"),
                (String) raw.get("scope"), (String) raw.get("category"), (String) raw.get("mode"),
                entryIds, tagInclude, tagExclude, strict, union, clamps.boost(), clamps.decay(), clamps.cap(),
                ((Number) raw.get("priority")).intValue(), LocalDateTime.parse((String) raw.get("createdAt")));
    }

    private static List<String> everyNthId(List<MuseMaterial> pool, int step) {
        return everyNthId(pool, step, 0, true);
    }

    private static List<String> everyNthId(List<MuseMaterial> pool, int step, int from) {
        return everyNthId(pool, step, from, true);
    }

    /** 取池内每 step 个 ID（from 起）；keep=true 取命中位，false 取未命中位（补集）。 */
    private static List<String> everyNthId(List<MuseMaterial> pool, int step, int from, boolean keep) {
        List<String> ids = new ArrayList<>();
        for (int position = from; position < pool.size(); position += step) ids.add(pool.get(position).getId());
        if (!keep) {
            java.util.Set<String> excluded = new java.util.LinkedHashSet<>(ids);
            ids = new ArrayList<>();
            for (MuseMaterial material : pool) if (!excluded.contains(material.getId())) ids.add(material.getId());
        }
        return ids;
    }

    /** 阶梯内取一个更早的 created_at（保障同级 priority 下的时序差）。 */
    private static String createdAtOlder(String createdAt) {
        for (String candidate : CREATED_AT_LADDER) {
            if (LocalDateTime.parse(candidate).isBefore(LocalDateTime.parse(createdAt))) return candidate;
        }
        return "2025-01-01T00:00:00";
    }

    private static String serializePreferenceVectors(List<Map<String, Object>> vectors) throws Exception {
        Map<String, Object> document = new LinkedHashMap<>();
        document.put("version", 1);
        document.put("algorithm", "java-random-v1/java-random-w1");
        document.put("vectorCount", vectors.size());
        document.put("materialFields", "name=n-<id>;summary=s-<id>;tags=t-<id>,shared;source=fixture;"
                + "appearance=a-<id>,background=b-<id> only when poolIndex%5==0 else null;"
                + "sourceUrl/personality/background/abilities/habits/relations=null otherwise;updatedAt=2026-01-01T00:00:01");
        document.put("preferenceFields", "selector/params 为 API raw 形态（钳制前）；settings 固定 "
                + "weightMin=0.1/weightMax=10.0/capMax=100.0（现网口径）；createdAt 阶梯含 "
                + "LocalDateTime.toString() 零秒省略形态；prefs.purposeId 恒 '*'（CLI draw 无目的通道）");
        document.put("vectors", vectors);
        return new ObjectMapper().writeValueAsString(document) + "\n";
    }

    private static Path preferenceFixturePath() {
        String override = System.getProperty("musectl.evals.out.prefs");
        if (override != null && !override.isBlank()) return Paths.get(override);
        Path moduleRelative = Paths.get("evals", "preference-draw-vectors.json");
        if (Files.isDirectory(moduleRelative.getParent())) return moduleRelative;
        return Paths.get("..", "evals", "preference-draw-vectors.json");
    }
}