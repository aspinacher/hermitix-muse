package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.model.MuseMaterial;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.*;

/**
 * V6 维度词条批次质量校验：每条内置词条只表达一个单一维度。
 * 原 V4「完整卡片」（六档案 + 三标签组合）已由 V6 迁移拆分；
 * 本测试在真实迁移后的 H2 上校验单维度格式与质量，不合格即阻断构建。
 */
class SeedQualityTest {
    private static final String BATCH = "v6-term-dim-20261201";
    private static final List<String> CATEGORIES = List.of("character", "historical-figure", "weapon", "prop",
            "plant", "animal", "clothing", "attraction", "landmark", "world", "faction", "event");
    /** 契约内的维度词表（由 docs/数据资料/归档/词条单一维度治理.md 定义）。 */
    private static final Set<String> DIMENSIONS = Set.of(
            "命名", "外观", "性格", "背景", "能力", "习惯", "关系", "标签", "身份", "表字", "别号", "本名");
    private static final Set<String> CORE_DIMENSIONS = Set.of("命名", "外观", "性格", "背景", "能力", "习惯", "关系");
    /** 虚构分类（预埋为主）：catalog 标记 fiction；真实分类标记 real。 */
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

    @Test void everyCategoryHasAtLeastTwentyTerms() {
        for (String category : CATEGORIES) {
            assertTrue(builtins(category).size() >= 20,
                    "分类 " + category + " 维度词条不足 20 条（e2e 同分类不重复抽卡依赖此下限）");
        }
    }

    @Test void allTermsCarryTheV6BatchTag() {
        for (String category : CATEGORIES) {
            for (MuseMaterial item : builtins(category)) {
                assertEquals(BATCH, item.getSeedBatch(), "维度词条必须带批次号: " + item.getId());
            }
        }
    }

    @Test void everyTermExpressesOneDimension() {
        for (String category : CATEGORIES) {
            for (MuseMaterial item : builtins(category)) {
                String[] parts = item.getName().split(" ", -1);
                assertEquals(2, parts.length,
                        "词条名须为「实体名 维度」两段: " + item.getId() + " => " + item.getName());
                String dim = parts[1].startsWith("标签·") ? "标签" : parts[1];
                assertTrue(DIMENSIONS.contains(dim),
                        "未知维度（不得把组合描述当词条）: " + item.getId() + " => " + dim);
                assertEquals(1, item.getTagList().size(),
                        "每条词条仅一个维度标签: " + item.getId());
                assertEquals(dim, item.getTagList().get(0),
                        "标签字段须与维度一致: " + item.getId());
                assertTrue(item.getSummary() != null && item.getSummary().length() >= 4,
                        "词条内容不能为空: " + item.getId());
                assertTrue(item.getSummary().length() <= 80,
                        "词条内容过长（疑似组合描述）: " + item.getId() + " => " + item.getSummary());
                assertNull(item.getAppearance(), "V6 词条不得回填复合档案列: " + item.getId());
                assertNull(item.getPersonality(), "V6 词条不得回填复合档案列: " + item.getId());
                assertNull(item.getBackground(), "V6 词条不得回填复合档案列: " + item.getId());
                assertNull(item.getAbilities(), "V6 词条不得回填复合档案列: " + item.getId());
                assertNull(item.getHabits(), "V6 词条不得回填复合档案列: " + item.getId());
                assertNull(item.getRelations(), "V6 词条不得回填复合档案列: " + item.getId());
            }
        }
    }

    @Test void everyCategoryCoversCoreDimensions() {
        for (String category : CATEGORIES) {
            Set<String> dims = new HashSet<>();
            for (MuseMaterial item : builtins(category)) {
                String dim = item.getName().split(" ")[1];
                if (dim.startsWith("标签·")) dim = "标签";
                dims.add(dim);
            }
            assertTrue(dims.containsAll(CORE_DIMENSIONS),
                    "分类 " + category + " 缺少核心维度: " + CORE_DIMENSIONS.stream().filter(d -> !dims.contains(d)).toList());
        }
    }

    @Test void termNamesAreUniqueInsideCategory() {
        for (String category : CATEGORIES) {
            Set<String> keys = new HashSet<>();
            for (MuseMaterial item : builtins(category)) {
                assertTrue(keys.add(item.getName().toLowerCase(Locale.ROOT)),
                        "分类内词条名不得重复: " + category + "/" + item.getName());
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

    @Test void termNamesCarryNoCompositeSegments() {
        for (String category : CATEGORIES) {
            for (MuseMaterial item : builtins(category)) {
                String name = item.getName();
                assertFalse(name.contains("，") || name.contains("、") || name.contains("；"),
                        "词条名不得含组合标点: " + item.getId() + " => " + name);
            }
        }
    }

    @Test void historicalFiguresHaveSplitIdentityDimensions() {
        for (MuseMaterial item : builtins("historical-figure")) {
            String name = item.getName();
            assertTrue(name.matches("[\\u4e00-\\u9fa5]{2,4} .+"),
                    "历史人物须为「真实姓名 维度」: " + item.getId() + " => " + name);
        }
    }

    @Test void termsContainNoPlaceholderTokens() {
        for (String category : CATEGORIES) {
            for (MuseMaterial item : builtins(category)) {
                String blob = item.getName() + "\n" + item.getSummary();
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

    @Test void noTermInventsCurrentStatus() {
        // 「当前状态」仅允许用户录入：V5 只加列不回填，V6 维度词条一律为空。
        for (String category : CATEGORIES) {
            for (MuseMaterial item : builtins(category)) {
                assertTrue(item.getCurrentStatus() == null || item.getCurrentStatus().isBlank(),
                        "词条不得编造「当前状态」: " + item.getId());
            }
        }
        MuseMaterial probe = data.mapper(MuseMaterialMapper.class)
                .findByCategoryAndName("character", "沈知微 命名", "");
        assertNotNull(probe, "探测用维度词条（沈知微 命名）必须存在");
        assertTrue(probe.getCurrentStatus() == null || probe.getCurrentStatus().isBlank());
    }

    private List<MuseMaterial> builtins(String category) {
        return service.allMaterials(category, "local").stream()
                .filter(item -> "builtin".equals(item.getSource())).toList();
    }
}