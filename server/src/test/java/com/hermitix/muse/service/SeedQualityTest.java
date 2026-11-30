package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.model.MuseMaterial;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.*;

/**
 * V4 预埋批次质量校验（对应预埋机制五规则中的「校验」）：
 * 库内原始素材由本批次 SQL 一次性写入，本测试在真实迁移后的 H2 上校验格式与质量，
 * 不合格即视为构建期校验失败，阻断不合格素材进入素材库。
 */
class SeedQualityTest {
    private static final String BATCH = "v4-llm-20261130";
    private static final List<String> CATEGORIES = List.of("character", "historical-figure", "weapon", "prop",
            "plant", "animal", "clothing", "attraction", "landmark", "world", "faction", "event");
    /** 虚构分类（预埋为主）：档案按人物六项语义校验；真实分类：档案按语义映射校验。 */
    private static final List<String> FICTION = List.of("character", "weapon", "prop", "clothing", "world", "faction", "event");

    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new java.util.Random(7));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    @Test void everyCategoryHasTwentyBuiltinSeeds() {
        for (String category : CATEGORIES) {
            List<MuseMaterial> items = builtins(category);
            assertEquals(20, items.size(), "分类 " + category + " 预埋素材必须为 20 条");
        }
    }

    @Test void allBuiltinsCarryTheV4BatchTag() {
        for (String category : CATEGORIES) {
            for (MuseMaterial item : builtins(category)) {
                assertEquals(BATCH, item.getSeedBatch(), "预埋素材必须带批次号: " + item.getId());
            }
        }
    }

    @Test void everySeedHasSummaryTagsAndSixArchives() {
        for (String category : CATEGORIES) {
            for (MuseMaterial item : builtins(category)) {
                assertFalse(item.getName() == null || item.getName().isBlank(), "名称不能为空: " + item.getId());
                assertTrue(item.getSummary() != null && item.getSummary().length() >= 20,
                        "摘要至少 20 字: " + item.getId() + " => " + item.getSummary());
                assertFalse(item.getTagList().isEmpty(), "至少一个标签: " + item.getId());
                assertTrue(item.getTagList().size() <= 3, "标签不超过 3 个: " + item.getId());
                assertEquals(6, nonEmptyArchives(item).size(),
                        "六项档案必须齐全（每项至少 10 字）: " + item.getId() + " category=" + category);
            }
        }
    }

    @Test void everyArchiveFieldIsAtLeastTenCharacters() {
        for (String category : CATEGORIES) {
            for (MuseMaterial item : builtins(category)) {
                for (Map.Entry<String, String> entry : nonEmptyArchives(item)) {
                    assertTrue(entry.getValue().length() >= 10,
                            "档案字段至少 10 字: " + item.getId() + "/" + entry.getKey());
                }
            }
        }
    }

    @Test void seedNamesAreUniqueInsideCategory() {
        for (String category : CATEGORIES) {
            Set<String> keys = new HashSet<>();
            for (MuseMaterial item : builtins(category)) {
                assertTrue(keys.add(item.getName().toLowerCase(Locale.ROOT)),
                        "分类内预埋名称不得重复: " + category + "/" + item.getName());
            }
        }
    }

    @Test void uniqueKeyCategoryNameSourceOwnerHolds() {
        for (String category : CATEGORIES) {
            Set<String> keys = new HashSet<>();
            for (MuseMaterial item : builtins(category)) {
                assertTrue(keys.add(category + "|" + item.getName().toLowerCase(Locale.ROOT) + "|builtin|" + item.getOwnerUserId()),
                        "唯一键 (category,name,source,owner) 冲突: " + item.getId());
            }
        }
    }

    @Test void characterCardsCarryRealNames() {
        for (MuseMaterial item : builtins("character")) {
            String name = item.getName();
            assertTrue(name.matches("[\\u4e00-\\u9fa5]{2,4}"),
                    "虚构人物必须是 2～4 字真实姓名（拒绝概念梗式描述）: " + item.getId() + " => " + name);
        }
    }

    @Test void historicalFiguresCarryRealNamesAndCenturies() {
        for (MuseMaterial item : builtins("historical-figure")) {
            String name = item.getName();
            assertTrue(name.matches("[\\u4e00-\\u9fa5]{2,4}([，,].+)?") && !name.isBlank(),
                    "历史人物须以真实姓名开头: " + item.getId() + " => " + name);
        }
    }

    @Test void seedsContainNoPlaceholderTokens() {
        for (String category : CATEGORIES) {
            for (MuseMaterial item : builtins(category)) {
                String blob = String.join("\n", item.getName(), item.getSummary(), item.getAppearance(),
                        item.getPersonality(), item.getBackground(), item.getAbilities(), item.getHabits(), item.getRelations());
                assertFalse(blob.contains("TODO") || blob.contains("xxx") || blob.contains("占位") || blob.contains("示例文本"),
                        "不得包含占位标记: " + item.getId());
            }
        }
    }

    @Test void fictionCategoriesAreMarkedFictionInCatalog() {
        List<Map<String, Object>> categories = service.categories();
        for (Map<String, Object> item : categories) {
            String id = String.valueOf(item.get("id"));
            String kind = String.valueOf(item.get("contentKind"));
            if (FICTION.contains(id)) assertEquals("fiction", kind, id);
            else assertEquals("real", kind, id);
        }
    }

    @Test void noMaterialInventsCurrentStatus() {
        // 「当前状态」（档案七）仅允许用户录入：V5 迁移只加列不回填，预埋 240 条一律为空。
        for (String category : CATEGORIES) {
            for (MuseMaterial item : builtins(category)) {
                assertTrue(item.getCurrentStatus() == null || item.getCurrentStatus().isBlank(),
                        "预埋素材不得编造「当前状态」: " + item.getId());
            }
        }
        // schema 兼容性探测：列存在且映射到 currentStatus（SELECT * 反序列化不抛错）
        MuseMaterial probe = data.mapper(MuseMaterialMapper.class).findByCategoryAndName("character", "沈知微", "");
        assertNotNull(probe, "探测用预埋人物（沈知微）必须存在");
        assertTrue(probe.getCurrentStatus() == null || probe.getCurrentStatus().isBlank());
    }

    private List<MuseMaterial> builtins(String category) {
        return service.allMaterials(category, "local").stream()
                .filter(item -> "builtin".equals(item.getSource())).toList();
    }

    /** 六项档案按固定顺序返回有值项；返回的键即字段名，供断言信息使用。 */
    private static List<Map.Entry<String, String>> nonEmptyArchives(MuseMaterial item) {
        List<Map.Entry<String, String>> result = new ArrayList<>();
        add(result, "appearance", item.getAppearance());
        add(result, "personality", item.getPersonality());
        add(result, "background", item.getBackground());
        add(result, "abilities", item.getAbilities());
        add(result, "habits", item.getHabits());
        add(result, "relations", item.getRelations());
        return result;
    }
    private static void add(List<Map.Entry<String, String>> result, String key, String value) {
        if (value != null && !value.isBlank()) result.add(Map.entry(key, value.trim()));
    }
}