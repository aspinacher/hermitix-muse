package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseDrawGroup;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseMaterialQuery;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.*;

class MuseServiceTest {
    private MuseH2DataAccess data;
    private FakeOnline online;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        online = new FakeOnline();
        service = new MuseService(data, online, new Random(42));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    @Test void categoriesComeFromDatabaseWithTwentyBuiltinsEach() {
        List<Map<String, Object>> categories = service.categories();
        assertEquals(12, categories.size());
        assertEquals(List.of("character", "historical-figure", "weapon", "prop", "plant", "animal",
                "clothing", "attraction", "landmark", "world", "faction", "event"),
                categories.stream().map(item -> String.valueOf(item.get("id"))).toList());
        for (Map<String, Object> item : categories) {
            assertTrue(((Number) item.get("builtinCount")).intValue() >= 20,
                    "每类内置词条至少 20 条（V6 单维度治理后每类约 200 条）: " + item.get("id"));
            assertTrue(((Number) item.get("cachedCount")).intValue() >= 20);
        }
    }

    @Test void builtinMaterialNamesDoNotRepeatInsideCategory() {
        for (Map<String, Object> category : service.categories()) {
            String id = String.valueOf(category.get("id"));
            List<MuseMaterial> items = service.allMaterials(id, "local").stream()
                    .filter(item -> "builtin".equals(item.getSource())).toList();
            assertTrue(items.size() >= 20, "分类 " + id + " 内置词条不足 20 条");
            Set<String> names = new HashSet<>();
            for (MuseMaterial item : items) {
                assertTrue(names.add(item.getName().toLowerCase(java.util.Locale.ROOT)), "分类内素材名称不得重复: " + id);
            }
        }
    }

    @Test void databaseCategoryEditsAreVisibleImmediately() {
        data.executeStatement("UPDATE muse_category SET label = '科幻人物' WHERE id = 'character'");
        assertEquals("科幻人物", service.categories().stream()
                .filter(item -> "character".equals(item.get("id"))).findFirst().orElseThrow().get("label"));
        MuseDrawResult result = service.draw(new MuseDrawRequest(List.of("character"), null, 1, "markdown", false, null, null, null, null, null), "local");
        assertTrue(result.content().contains("科幻人物"), "格式化输出的分类名应来自数据库");
        assertTrue(result.content().contains("虚构人物") == false);
        data.executeStatement("UPDATE muse_category SET label = '虚构人物' WHERE id = 'character'");
    }

    @Test void directDatabaseMaterialEditsAreVisibleImmediately() {
        String id = "term-character-1";
        String original = service.allMaterials("character", "local").stream()
                .filter(item -> id.equals(item.getId())).findFirst().orElseThrow().getName();
        data.executeStatement("UPDATE muse_material SET name = '改名后的星图师' WHERE id = '" + id + "'");
        assertTrue(service.materialsPage(new MuseMaterialQuery("character", "改名后的星图师", null, "recent", 1, 50), "local").getItems().stream()
                .anyMatch(item -> id.equals(item.getId())), "直接改库后检索应立即可见");
        assertTrue(service.allMaterials("character", "local").stream()
                .anyMatch(item -> id.equals(item.getId()) && "改名后的星图师".equals(item.getName())),
                "直接改库后完整素材列表应立即可见（绕过检索扫描上限）");
        MuseDrawResult result = service.draw(new MuseDrawRequest(List.of("character"), null, 20, "text", false, null, 5L, null, null, null), "local");
        Set<String> currentNames = service.allMaterials("character", "local").stream()
                .map(MuseMaterial::getName).collect(java.util.stream.Collectors.toSet());
        assertTrue(result.groups().stream().flatMap(group -> group.items().stream())
                .allMatch(item -> currentNames.contains(item.getName())), "抽卡结果应来自当前池中条目");
        data.executeStatement("UPDATE muse_material SET name = '" + original + "' WHERE id = '" + id + "'");
    }

    @Test void offlineTwentyRoundsAreSupportedAndReproducible() {
        // 用户确认的产品边界：离线也必须支持 20 轮；素材池 20 条/类，恰好支持单分类 20 轮无重复。
        MuseDrawRequest request = new MuseDrawRequest(List.of("plant"), null, 20, "json", false, null, 20261130L, null, null, null);
        MuseDrawResult first = service.draw(request, "local");
        MuseDrawResult second = service.draw(request, "local");
        assertEquals(20, first.groups().size());
        Set<String> names = new HashSet<>();
        for (MuseDrawGroup group : first.groups()) {
            assertEquals(1, group.items().size());
            names.add(group.items().get(0).getName());
        }
        assertEquals(20, names.size(), "同分类 20 轮内不允许重复");
        assertEquals(first.groups(), second.groups());
        assertEquals(first.catalogFingerprint(), second.catalogFingerprint());
        MuseDrawResult multi = service.draw(new MuseDrawRequest(List.of("plant", "animal", "weapon"), null, 20, "text", false, null, null, null, null, null), "local");
        assertEquals(20, multi.groups().size());
    }

    @Test void drawsExactCombinationsWithoutRepeatingWithinCategory() {
        MuseDrawResult result = service.draw(new MuseDrawRequest(
                List.of("character", "weapon", "world"), null, 4, "markdown", false, null, null, null, null, null), "u1");
        assertEquals(4, result.groups().size());
        Map<String, Set<String>> names = new java.util.HashMap<>();
        for (MuseDrawGroup group : result.groups()) {
            assertEquals(3, group.items().size());
            assertEquals(List.of("character", "weapon", "world"), group.items().stream().map(MuseMaterial::getCategory).toList());
            for (MuseMaterial item : group.items()) names.computeIfAbsent(item.getCategory(), ignored -> new HashSet<>()).add(item.getName());
        }
        assertEquals(4, names.get("character").size());
        assertEquals(4, names.get("weapon").size());
        assertEquals(4, names.get("world").size());
        assertTrue(result.content().contains("# 灵感组合 1"));
        assertTrue(result.content().contains("虚构人物"));
        assertEquals("markdown", result.format());
        assertNotNull(result.id());
    }

    @Test void seededDrawsAreReproducibleAndEveryResultExposesItsSeed() {
        MuseDrawRequest request = new MuseDrawRequest(List.of("character", "weapon"), null, 5, "json", false, null, 20261123L, null, null, null);
        MuseDrawResult first = service.draw(request, "u1");
        MuseDrawResult second = service.draw(request, "u1");
        assertEquals(first.seed(), 20261123L);
        assertEquals(first.groups(), second.groups());
        assertNotEquals(first.id(), second.id());
        MuseDrawResult random = service.draw(new MuseDrawRequest(List.of("character"), null, 1, "text", false, null, null, null, null, null), "u1");
        assertNotNull(random.seed());
        assertEquals(random.seed(), service.history("u1", 1).get(0).get("seed"));
    }
    @Test void rendersJsonAndPlainText() throws Exception {
        MuseDrawResult json = service.draw(new MuseDrawRequest(List.of("plant"), null, 2, "json", false, null, null, null, null, null), "u1");
        JsonNode root = new ObjectMapper().readTree(json.content());
        assertEquals(2, root.get("groups").size());
        assertEquals(json.id(), root.get("drawId").asText());
        MuseDrawResult text = service.draw(new MuseDrawRequest(List.of("animal"), null, 1, "text", false, null, null, null, null, null), "u1");
        assertTrue(text.content().contains("灵感组合 1"));
        assertFalse(text.content().contains("{"));
    }

    @Test void onlineFailureFallsBackToBuiltinAndReportsWarning() {
        online.failure = new IllegalStateException("network unavailable");
        MuseDrawResult result = service.draw(new MuseDrawRequest(List.of("character", "prop"), null, 2, "text", true, null, null, null, null, null), "u1");
        assertEquals(2, result.groups().size());
        assertEquals(2, result.warnings().size());
        assertTrue(result.warnings().get(0).contains("本地素材"));
    }

    @Test void onlineMaterialsAreMergedPersistedAndSourceLinked() {
        online.items = List.of(material("character", "星港引路人"), material("character", "时间典当商"));
        MuseDrawResult result = service.draw(new MuseDrawRequest(List.of("character"), null, 1, "json", true, "星际", null, null, null, null), "u1");
        assertEquals(1, online.calls);
        assertEquals("星际", online.lastQuery);
        List<MuseMaterial> stored = data.mapper(MuseMaterialMapper.class).listByCategory("character", 100);
        assertTrue(stored.stream().anyMatch(m -> m.getName().equals("星港引路人")));
        assertTrue(stored.stream().allMatch(m -> m.getSourceUrl() == null || m.getSourceUrl().startsWith("https://")));
        assertEquals(0, result.warnings().size());
    }

    @Test void historyIsUserScopedAndContainsFormattedOutput() {
        MuseDrawResult mine = service.draw(new MuseDrawRequest(List.of("event"), null, 1, "markdown", false, null, null, null, null, null), "u1");
        service.draw(new MuseDrawRequest(List.of("event"), null, 1, "text", false, null, null, null, null, null), "u2");
        List<Map<String, Object>> u1 = service.history("u1", 20);
        List<Map<String, Object>> u2 = service.history("u2", 20);
        assertEquals(1, u1.size());
        assertEquals(mine.id(), u1.get(0).get("id"));
        assertTrue(String.valueOf(u1.get(0).get("content")).contains("灵感组合"));
        assertEquals(1, u2.size());
        assertNotEquals(mine.id(), u2.get(0).get("id"));
    }

    @Test void rejectsInvalidRequestsAndInsufficientMaterial() {
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of(), null, 1, "text", false, null, null, null, null, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("character", "character"), null, 1, "text", false, null, null, null, null, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("missing"), null, 1, "text", false, null, null, null, null, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("plant"), null, 0, "text", false, null, null, null, null, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("plant"), null, 21, "text", false, null, null, null, null, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("plant"), null, 1, "yaml", false, null, null, null, null, null), "u1"));
        // 20 轮离线要求单分类至少 20 条；把 V6 词条池缩到 19 条后必须失败并给出可读提示
        List<MuseMaterial> plantBuiltin = service.allMaterials("plant", "local").stream()
                .filter(item -> "builtin".equals(item.getSource())).toList();
        for (MuseMaterial item : plantBuiltin.subList(19, plantBuiltin.size())) {
            data.executeStatement("DELETE FROM muse_material WHERE id = '" + item.getId() + "'");
        }
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.draw(new MuseDrawRequest(List.of("plant"), null, 20, "text", false, null, null, null, null, null), "u1"));
        assertTrue(failure.getMessage().contains("无法无重复抽取"), failure.getMessage());
    }

    @Test void drawPoolIncludesEveryAccessibleMaterialBeyondScanLimit() {
        int builtinBefore = service.allMaterials("plant", "local").size();
        for (int index = 0; index < 1010; index++) insertMaterial("plant", "池完整性素材" + index);
        List<MuseMaterial> pool = service.allMaterials("plant", "local");
        assertEquals(1010 + builtinBefore, pool.size());
        assertTrue(pool.stream().anyMatch(m -> m.getName().equals("池完整性素材1009")));
        MuseDrawResult result = service.draw(new MuseDrawRequest(List.of("plant"), null, 20, "text", false, null, 7L, null, null, null), "local");
        assertEquals(20, result.groups().size());
        assertEquals(pool.size() > 1000, true);
    }

    @Test void materialListsUseDeterministicOrderForEqualTimestamps() {
        LocalDateTime same = LocalDateTime.of(2026, 11, 29, 12, 0, 0);
        List<String> ids = new ArrayList<>();
        for (int index = 0; index < 5; index++) {
            MuseMaterial material = insertMaterial("plant", "同秒素材" + index, same);
            ids.add(material.getId());
        }
        List<String> first = service.allMaterials("plant", "local").stream()
                .map(MuseMaterial::getId).toList();
        List<String> second = service.allMaterials("plant", "local").stream()
                .map(MuseMaterial::getId).toList();
        assertEquals(first, second, "相同时间戳的素材顺序必须稳定");
        List<String> inserted = first.stream().filter(ids::contains).toList();
        assertEquals(ids.stream().sorted(Comparator.reverseOrder()).toList(), inserted,
                "同时间戳记录应按 id 降序给出确定性顺序");
    }

    @Test void onlineRefreshCacheStaysBoundedUnderDistinctQueries() {
        for (int index = 0; index < MuseService.REFRESH_CACHE_CAP + 20; index++) {
            service.refresh(List.of("character"), "query-" + index, 5);
        }
        synchronized (service.refreshTimes) {
            assertTrue(service.refreshTimes.size() <= MuseService.REFRESH_CACHE_CAP,
                    "刷新时间戳缓存必须有容量上限，实际 " + service.refreshTimes.size());
        }
    }

    private MuseMaterial insertMaterial(String category, String name) {
        return insertMaterial(category, name, LocalDateTime.now());
    }
    private MuseMaterial insertMaterial(String category, String name, LocalDateTime createdAt) {
        MuseMaterial material = new MuseMaterial();
        material.setId(UUID.randomUUID().toString());
        material.setCategory(category);
        material.setName(name);
        material.setSummary("用于验证素材池与排序行为的足够长的素材描述文本。");
        material.setSource("custom");
        material.setOwnerUserId("local");
        material.setTags("测试");
        material.setCreatedAt(createdAt);
        material.setUpdatedAt(createdAt);
        data.mapper(MuseMaterialMapper.class).insert(material);
        return material;
    }

    private static MuseMaterial material(String category, String name) {
        MuseMaterial m = new MuseMaterial();
        m.setId(UUID.randomUUID().toString());
        m.setCategory(category); m.setName(name); m.setSummary("来自网络的创作素材");
        m.setSource("wikipedia"); m.setSourceUrl("https://zh.wikipedia.org/wiki/" + name);
        m.setTags("网络,灵感"); m.setCreatedAt(LocalDateTime.now());
        return m;
    }

    static final class FakeOnline implements MuseOnlineProvider {
        int calls;
        String lastQuery;
        List<MuseMaterial> items = new ArrayList<>();
        RuntimeException failure;
        @Override public List<MuseMaterial> search(MuseCategory category, String query, int limit) {
            calls++; lastQuery = query;
            if (failure != null) throw failure;
            return items.stream().filter(m -> m.getCategory().equals(category.id())).limit(limit).toList();
        }
    }
}
