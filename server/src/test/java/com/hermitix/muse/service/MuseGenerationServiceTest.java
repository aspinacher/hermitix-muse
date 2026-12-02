package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseMaterial;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 回退生成引擎测试（对应预埋机制五规则中的「缺失回退」「版本记录」「去重」）：
 * 虚构分类素材池不足时用 muse_vocab 词库 + 模板生成并落库；真实分类不足报可读错误；
 * 生成物料与手工物料过同一套质量闸门，且同名幂等回读、绝不重复写入。
 */
class MuseGenerationServiceTest {
    private static final String BATCH = MuseGenerationService.GENERATION_BATCH;

    private MuseH2DataAccess data;
    private MuseService service;
    private MuseGenerationService generation;
    private MuseRuntimeCatalog catalog;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new java.util.Random(7));
        generation = new MuseGenerationService(data);
        catalog = new MuseRuntimeCatalog(data);
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    private void deleteMaterials(String category) {
        data.executeStatement("DELETE FROM muse_material WHERE category = '" + category + "'");
    }
    private MuseCategory category(String id) { return catalog.category(id); }
    private List<MuseMaterial> pool(String categoryId) {
        return new ArrayList<>(data.mapper(MuseMaterialMapper.class).listAccessibleAll(categoryId, "local"));
    }

    @Test void fictionShortPoolIsToppedUpByVocabTemplates() {
        deleteMaterials("character");
        MuseCategory character = category("character");
        List<MuseMaterial> shortPool = new ArrayList<>();
        generation.ensurePoolCapacity(character, shortPool, 5);
        assertEquals(5, shortPool.size(), "虚构分类池不足时必须由词库+模板生成补足");
        for (MuseMaterial item : shortPool) {
            assertEquals("generated", item.getSource());
            assertEquals(BATCH, item.getSeedBatch(), "生成素材必须带生成批次号（版本记录）");
            assertEquals("", item.getOwnerUserId(), "生成素材全局共享，owner 为空");
            assertFalse(item.getName() == null || item.getName().isBlank());
            assertTrue(item.getSummary().length() >= 20, "摘要至少 20 字: " + item.getSummary());
            assertFalse(item.getTagList().isEmpty());
            assertTrue(item.getTagList().size() <= 8);
            for (String tag : item.getTagList()) {
                assertFalse(tag.isEmpty() || tag.length() > 24 || tag.contains(","));
            }
            for (String archive : List.of(item.getAppearance(), item.getPersonality(), item.getBackground(),
                    item.getAbilities(), item.getHabits(), item.getRelations())) {
                assertNotNull(archive, "六项档案必须齐全");
                assertTrue(archive.length() >= 10, "档案字段至少 10 字: " + archive);
            }
            assertTrue(item.getCurrentStatus() == null || item.getCurrentStatus().isBlank(),
                    "回退生成不得编造「当前状态」: " + item.getId());
        }
        Set<String> names = new HashSet<>();
        for (MuseMaterial item : shortPool) {
            assertTrue(names.add(item.getName().toLowerCase(Locale.ROOT)), "类内名称不得重复: " + item.getName());
        }
        assertEquals(5, pool("character").size(), "生成素材必须落库");
    }

    @Test void generationIsIdempotentAgainstExistingRows() {
        deleteMaterials("character");
        generation.ensurePoolCapacity(category("character"), new ArrayList<>(), 4);
        assertEquals(4, pool("character").size());
        // 第二次以重新读取的池调用：库内已有生成素材被回读复用，绝不重复写入
        List<MuseMaterial> second = pool("character");
        generation.ensurePoolCapacity(category("character"), second, 4);
        assertEquals(4, second.size(), "已有素材须被复用而不是再次生成");
        assertEquals(4, pool("character").size(), "幂等回读不得产生新写入");
    }

    @Test void repeatedGenerationGrowsPoolWithoutDuplicates() {
        deleteMaterials("weapon");
        generation.ensurePoolCapacity(category("weapon"), new ArrayList<>(), 4);
        List<MuseMaterial> grown = pool("weapon");
        generation.ensurePoolCapacity(category("weapon"), grown, 9);
        assertEquals(9, grown.size(), "再次不足时继续生成补足");
        Set<String> names = new HashSet<>();
        for (MuseMaterial item : grown) {
            assertTrue(names.add(item.getName().toLowerCase(Locale.ROOT)), "名称重复: " + item.getName());
        }
        assertEquals(9, pool("weapon").size());
    }

    @Test void everyFictionCategoryHasWorkingTemplates() {
        for (String id : List.of("character", "weapon", "prop", "clothing", "world", "faction", "event")) {
            deleteMaterials(id);
            List<MuseMaterial> items = new ArrayList<>();
            generation.ensurePoolCapacity(category(id), items, 2);
            assertEquals(2, items.size(), "分类 " + id + " 必须能回退生成");
            assertEquals(2, pool(id).size(), "分类 " + id + " 生成素材必须落库");
        }
    }

    @Test void realCategoryShortPoolFailsReadably() {
        deleteMaterials("historical-figure");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> generation.ensurePoolCapacity(category("historical-figure"), new ArrayList<>(), 2));
        assertTrue(failure.getMessage().contains("真实素材分类"), "错误必须点明是真实分类: " + failure.getMessage());
        assertTrue(failure.getMessage().contains("联网补全"), "错误必须给出可读出路: " + failure.getMessage());
        assertEquals(0, pool("historical-figure").size(), "真实分类不足时不得生成任何素材");
    }

    @Test void missingVocabSlotFailsReadably() {
        data.executeStatement("DELETE FROM muse_vocab WHERE category = 'world' AND slot = 'wonder'");
        IllegalStateException failure = assertThrows(IllegalStateException.class,
                () -> generation.ensurePoolCapacity(category("world"), new ArrayList<>(), 2));
        assertTrue(failure.getMessage().contains("muse_vocab"), "错误必须指向词库表: " + failure.getMessage());
        assertTrue(failure.getMessage().contains("wonder"), "错误必须点明缺失词位: " + failure.getMessage());
    }

    @Test void drawFallsBackWhenFictionPoolIsShort() {
        deleteMaterials("character");
        var result = service.draw(new MuseDrawRequest(List.of("character"), null, 3, "markdown", false, null, 42L, null, null, null), "local");
        assertEquals(3, result.groups().size(), "虚构分类池不足时抽卡应回退生成后照常完成");
        for (var group : result.groups()) {
            for (MuseMaterial item : group.items()) {
                assertEquals("generated", item.getSource(), "抽卡结果应来自回退生成素材");
            }
        }
        assertEquals(3, pool("character").size(), "回退生成的素材应落库供下次直接使用");
    }

    @Test void drawStillFailsReadablyForRealCategory() {
        deleteMaterials("landmark");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.draw(new MuseDrawRequest(List.of("landmark"), null, 3, "markdown", false, null, 42L, null, null, null), "local"));
        assertTrue(failure.getMessage().contains("联网补全"), "真实分类不足应给出可读错误: " + failure.getMessage());
    }

    @Test void generatedPoolExtendsTheSeededPool() {
        // 预埋维度词条仍在池中时，生成素材追加其后，两类共存且名称不冲突
        List<MuseMaterial> items = pool("event");
        long builtinBefore = items.stream().filter(item -> "builtin".equals(item.getSource())).count();
        assertTrue(builtinBefore >= 20, "预埋批次必须至少提供 20 条内置词条");
        int needed = items.size() + 5;
        generation.ensurePoolCapacity(category("event"), items, needed);
        assertEquals(needed, items.size(), "池不足时补齐到所需数量（预埋词条 + 生成词条）");
        assertEquals(5, items.stream().filter(item -> "generated".equals(item.getSource())).count());
        assertEquals(builtinBefore, items.stream().filter(item -> "builtin".equals(item.getSource())).count());
        Set<String> names = new HashSet<>();
        for (MuseMaterial item : items) {
            assertTrue(names.add(item.getName().toLowerCase(Locale.ROOT)), "名称冲突: " + item.getName());
        }
    }
}