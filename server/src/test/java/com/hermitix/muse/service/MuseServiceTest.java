package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseDrawGroup;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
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

    @Test void categoryRegistryCoversCreativeWritingDomains() {
        assertTrue(MuseCategory.ids().containsAll(List.of("character", "historical-figure", "weapon", "prop",
                "plant", "animal", "clothing", "attraction", "landmark", "world", "faction", "event")));
        assertTrue(service.categories().size() >= 12);
    }

    @Test void drawsExactCombinationsWithoutRepeatingWithinCategory() {
        MuseDrawResult result = service.draw(new MuseDrawRequest(
                List.of("character", "weapon", "world"), 4, "markdown", false, null), "u1");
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
        assertTrue(result.content().contains("## 角色") || result.content().contains("虚构人物"));
        assertEquals("markdown", result.format());
        assertNotNull(result.id());
    }

    @Test void seededDrawsAreReproducibleAndEveryResultExposesItsSeed() {
        MuseDrawRequest request = new MuseDrawRequest(List.of("character", "weapon"), 5, "json", false, null, 20261123L);
        MuseDrawResult first = service.draw(request, "u1");
        MuseDrawResult second = service.draw(request, "u1");
        assertEquals(first.seed(), 20261123L);
        assertEquals(first.groups(), second.groups());
        assertNotEquals(first.id(), second.id());
        MuseDrawResult random = service.draw(new MuseDrawRequest(List.of("character"), 1, "text", false, null), "u1");
        assertNotNull(random.seed());
        assertEquals(random.seed(), service.history("u1", 1).get(0).get("seed"));
    }
    @Test void rendersJsonAndPlainText() throws Exception {
        MuseDrawResult json = service.draw(new MuseDrawRequest(List.of("plant"), 2, "json", false, null), "u1");
        JsonNode root = new ObjectMapper().readTree(json.content());
        assertEquals(2, root.get("groups").size());
        assertEquals(json.id(), root.get("drawId").asText());
        MuseDrawResult text = service.draw(new MuseDrawRequest(List.of("animal"), 1, "text", false, null), "u1");
        assertTrue(text.content().contains("灵感组合 1"));
        assertFalse(text.content().contains("{"));
    }

    @Test void onlineFailureFallsBackToBuiltinAndReportsWarning() {
        online.failure = new IllegalStateException("network unavailable");
        MuseDrawResult result = service.draw(new MuseDrawRequest(List.of("character", "prop"), 2, "text", true, null), "u1");
        assertEquals(2, result.groups().size());
        assertEquals(2, result.warnings().size());
        assertTrue(result.warnings().get(0).contains("本地素材"));
    }

    @Test void onlineMaterialsAreMergedPersistedAndSourceLinked() {
        online.items = List.of(material("character", "星港引路人"), material("character", "时间典当商"));
        MuseDrawResult result = service.draw(new MuseDrawRequest(List.of("character"), 1, "json", true, "星际"), "u1");
        assertEquals(1, online.calls);
        assertEquals("星际", online.lastQuery);
        List<MuseMaterial> stored = data.mapper(MuseMaterialMapper.class).listByCategory("character", 100);
        assertTrue(stored.stream().anyMatch(m -> m.getName().equals("星港引路人")));
        assertTrue(stored.stream().allMatch(m -> m.getSourceUrl() == null || m.getSourceUrl().startsWith("https://")));
        assertEquals(0, result.warnings().size());
    }

    @Test void historyIsUserScopedAndContainsFormattedOutput() {
        MuseDrawResult mine = service.draw(new MuseDrawRequest(List.of("event"), 1, "markdown", false, null), "u1");
        service.draw(new MuseDrawRequest(List.of("event"), 1, "text", false, null), "u2");
        List<Map<String, Object>> u1 = service.history("u1", 20);
        List<Map<String, Object>> u2 = service.history("u2", 20);
        assertEquals(1, u1.size());
        assertEquals(mine.id(), u1.get(0).get("id"));
        assertTrue(String.valueOf(u1.get(0).get("content")).contains("灵感组合"));
        assertEquals(1, u2.size());
        assertNotEquals(mine.id(), u2.get(0).get("id"));
    }

    @Test void rejectsInvalidRequestsAndInsufficientMaterial() {
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of(), 1, "text", false, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("character", "character"), 1, "text", false, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("missing"), 1, "text", false, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("plant"), 0, "text", false, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("plant"), 21, "text", false, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("plant"), 1, "yaml", false, null), "u1"));
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(List.of("plant"), 20, "text", false, null), "u1"));
    }

    @Test void drawPoolIncludesEveryAccessibleMaterialBeyondScanLimit() {
        for (int index = 0; index < 1010; index++) insertMaterial("plant", "池完整性素材" + index);
        List<MuseMaterial> pool = service.allMaterials(MuseCategory.PLANT, "local");
        assertEquals(1010 + MuseSeedCatalog.size(MuseCategory.PLANT), pool.size());
        assertTrue(pool.stream().anyMatch(m -> m.getName().equals("池完整性素材1009")));
        MuseDrawResult result = service.draw(new MuseDrawRequest(List.of("plant"), 20, "text", false, null, 7L), "local");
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
        List<String> first = service.allMaterials(MuseCategory.PLANT, "local").stream()
                .map(MuseMaterial::getId).toList();
        List<String> second = service.allMaterials(MuseCategory.PLANT, "local").stream()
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
