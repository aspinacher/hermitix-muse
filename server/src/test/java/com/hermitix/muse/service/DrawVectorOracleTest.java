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
 * 三端 CLI S3 离线抽卡 oracle 向量夹具（设计 §4.2 前置条件 2）：
 * 用服务端真实代码路径（{@link MuseService#uniformTake} + {@link MuseService#catalogFingerprint}）
 * 生成 ≥1000 组跨「种子 × 池规模 × count × 分类数」的确定性向量，落 {@code evals/draw-vectors.json}，
 * 供 muse-core 的 Rust 移植逐字节回放（{@code crates/muse-core} oracle 测试）。
 *
 * <p>夹具字段派生公式（与 Rust 回放侧约定一致，派生值仅进测试夹具）：
 * <ul>
 *   <li>name = {@code n-<id>}；summary = {@code s-<id>}；tags = {@code t-<id>,shared}；source = {@code fixture}；</li>
 *   <li>sourceUrl / personality / background / abilities / habits / relations 恒 null（null 摘要路径）；</li>
 *   <li>appearance = {@code a-<id>}、background 同规则仅当池序号 % 5 == 0（非 null 分支）；</li>
 *   <li>updatedAt 固定 {@code 2026-01-01T00:00:00}。</li>
 * </ul>
 *
 * <p>用法：默认模式重生并与已提交夹具逐字节比对；{@code -Dmusectl.evals.regenerate=true} 才写盘
 * （新增维度后手工再生成）；{@code -Dmusectl.evals.out=<path>} 覆盖输出路径（mvn 默认相对 server/ 的 {@code ../evals/draw-vectors.json}）。
 */
final class DrawVectorOracleTest {

    private static final int VECTOR_COUNT = 1080;
    private static final long SEED_STRIDE = 0x9E3779B97F4A7C15L;
    private static final LocalDateTime FIXTURE_UPDATED_AT = LocalDateTime.parse("2026-01-01T00:00:01");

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
                List<MuseMaterial> selected = MuseService.uniformTake(category, pool, shared, count);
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
}