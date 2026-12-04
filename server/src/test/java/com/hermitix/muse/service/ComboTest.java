package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseComboMapper;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.mapper.MuseTagMapper;
import com.hermitix.muse.model.MuseComboInput;
import com.hermitix.muse.model.MuseComboSlot;
import com.hermitix.muse.model.MuseMaterialInput;
import com.hermitix.muse.model.MuseTag;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** 组合模板（V13 / 组合化重设计 P1）领域验收：CRUD、槽位校验、停用语义、维度字典。 */
class ComboTest {
    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new java.util.Random(7));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    /** 便捷素材：summary 长度需过校验，故用足量描述文本；默认归属 character 分类、local 所有者。 */
    private String material(String name) {
        return String.valueOf(service.createMaterial(new MuseMaterialInput("character", name,
                "用于组合槽位验收的完整素材描述文本，长度足以通过服务端最小长度校验。", List.of()), "local").getId());
    }

    private MuseComboInput.ComboSlotSpec slot(String name, String categoryId) {
        return new MuseComboInput.ComboSlotSpec(name, categoryId, null, List.of(), 1);
    }

    @Test void combo01CreateAndListWithSlots() {
        String entryId = material("林间刀客");
        Map<String, Object> combo = service.createCombo(new MuseComboInput("林间遭遇", "暗黑武侠组合",
                List.of(slot("遭遇者", "character"),
                        new MuseComboInput.ComboSlotSpec("随身器物", null, null, List.of(entryId), 1))), "local");
        assertEquals("ENABLED", combo.get("status"));
        assertEquals("林间遭遇", combo.get("name"));
        assertEquals("暗黑武侠组合", combo.get("description"));
        Map<String, Object> fetched = service.combo("local", (String) combo.get("id"));
        assertEquals(combo.get("id"), fetched.get("id"));
        assertEquals("林间遭遇", fetched.get("name"));
        @SuppressWarnings("unchecked") List<Map<String, Object>> slots = (List<Map<String, Object>>) combo.get("slots");
        assertEquals(2, slots.size());
        assertEquals(0, ((Number) slots.get(0).get("slotIndex")).intValue());
        assertEquals("遭遇者", slots.get(0).get("name"));
        assertEquals("character", slots.get(0).get("categoryId"));
        assertEquals(1, ((Number) slots.get(1).get("slotIndex")).intValue());
        assertEquals(List.of(entryId), slots.get(1).get("entryIds"));
        assertEquals(1, service.combos("local").size());
    }

    @Test void combo02NameValidationAndUniqueness() {
        IllegalArgumentException empty = assertThrows(IllegalArgumentException.class,
                () -> service.createCombo(new MuseComboInput(" ", null, List.of(slot("遭遇者", "character"))), "local"));
        assertTrue(empty.getMessage().contains("组合名称不能为空"));
        service.createCombo(new MuseComboInput("林间遭遇", null, List.of(slot("遭遇者", "character"))), "local");
        IllegalArgumentException clash = assertThrows(IllegalArgumentException.class,
                () -> service.createCombo(new MuseComboInput("林间遭遇", null, List.of(slot("遭遇者", "character"))), "local"));
        assertTrue(clash.getMessage().contains("已存在同名组合"));
    }

    @Test void combo03SlotValidationRules() {
        IllegalArgumentException noSlots = assertThrows(IllegalArgumentException.class,
                () -> service.createCombo(new MuseComboInput("空组合", null, List.of()), "local"));
        assertTrue(noSlots.getMessage().contains("至少要有一个槽位"));
        IllegalArgumentException noSource = assertThrows(IllegalArgumentException.class,
                () -> service.createCombo(new MuseComboInput("无来源", null,
                        List.of(new MuseComboInput.ComboSlotSpec("空槽", null, null, List.of(), 1))), "local"));
        assertTrue(noSource.getMessage().contains("至少需要一种候选来源"));
        IllegalArgumentException badCount = assertThrows(IllegalArgumentException.class,
                () -> service.createCombo(new MuseComboInput("超张数", null,
                        List.of(new MuseComboInput.ComboSlotSpec("遭遇者", "character", null, List.of(), 9))), "local"));
        assertTrue(badCount.getMessage().contains("每槽张数"));
        IllegalArgumentException unknownCategory = assertThrows(IllegalArgumentException.class,
                () -> service.createCombo(new MuseComboInput("未知分类", null, List.of(slot("遭遇者", "no-such"))), "local"));
        assertTrue(unknownCategory.getMessage().contains("no-such") || unknownCategory.getMessage().contains("分类"));
        IllegalArgumentException unknownTag = assertThrows(IllegalArgumentException.class,
                () -> service.createCombo(new MuseComboInput("未知标签", null, List.of(
                        new MuseComboInput.ComboSlotSpec("遭遇者", null,
                                new MuseComboInput.TagFilter(List.of("no-such-tag"), List.of()), List.of(), 1))), "local"));
        assertTrue(unknownTag.getMessage().contains("标签"));
    }

    @Test void combo04UpdateReplacesSlotsAndKeepsStatus() {
        Map<String, Object> created = service.createCombo(new MuseComboInput("初始组合", null,
                List.of(slot("遭遇者", "character"))), "local");
        String id = String.valueOf(created.get("id"));
        String entryId = material("替换词条");
        Map<String, Object> updated = service.updateCombo(id, new MuseComboInput("改名组合", "新说明",
                List.of(new MuseComboInput.ComboSlotSpec("器物", null, null, List.of(entryId), 2))), "local");
        assertEquals("改名组合", updated.get("name"));
        assertEquals("新说明", updated.get("description"));
        @SuppressWarnings("unchecked") List<Map<String, Object>> slots = (List<Map<String, Object>>) updated.get("slots");
        assertEquals(1, slots.size());
        assertEquals("器物", slots.get(0).get("name"));
        assertEquals(2, ((Number) slots.get(0).get("count")).intValue());
        assertEquals(List.of(entryId), slots.get(0).get("entryIds"));
    }

    @Test void combo05DisableEnableAndDelete() {
        Map<String, Object> created = service.createCombo(new MuseComboInput("生命周期", null,
                List.of(slot("遭遇者", "character"))), "local");
        String id = String.valueOf(created.get("id"));
        assertEquals("DISABLED", service.setComboStatus(id, false, "local").get("status"));
        Map<String, Object> combo = service.combos("local").stream()
                .filter(item -> id.equals(item.get("id"))).findFirst().orElseThrow();
        assertEquals("DISABLED", combo.get("status"));
        IllegalArgumentException blocked = assertThrows(IllegalArgumentException.class,
                () -> service.updateCombo(id, new MuseComboInput("改名被拒", null, List.of(slot("遭遇者", "character"))), "local"));
        assertTrue(blocked.getMessage().contains("已停用"));
        assertEquals("ENABLED", service.setComboStatus(id, true, "local").get("status"));
        Map<String, Object> deleted = service.deleteCombo(id, "local");
        assertEquals(true, deleted.get("deleted"));
        assertTrue(service.combos("local").isEmpty());
    }

    @Test void combo06UpdateUnknownComboIsResourceError() {
        IllegalArgumentException missing = assertThrows(IllegalArgumentException.class,
                () -> service.updateCombo("no-such-combo", new MuseComboInput("任意", null,
                        List.of(slot("遭遇者", "character"))), "local"));
        assertTrue(missing.getMessage().contains("组合不存在或无权访问"));
    }

    @Test void combo07TagDimensionBackfillAndDictionary() {
        // V13 回填：档案维度标签 dimension=自身名；元维度「标签」→「主题」；bootstrap 字典按维度计数。
        Map<String, Object> bootstrap = service.bootstrap("local");
        @SuppressWarnings("unchecked") Map<String, Object> dimensions = (Map<String, Object>) bootstrap.get("tagDimensions");
        assertEquals(12, dimensions.size(), "11 档案维度 + 主题");
        assertEquals(1, ((Number) dimensions.get("命名")).intValue());
        assertEquals(1, ((Number) dimensions.get("主题")).intValue());
        List<MuseTag> tags = service.tags("local");
        for (MuseTag tag : tags) {
            assertEquals("标签".equals(tag.getName()) ? "主题" : tag.getName(), tag.getDimension(),
                    "回填规则：档案维度=自身名；元维度「标签」=「主题」");
        }
        // 维度回填覆盖存量关联行：任何被关联标签 dimension 均非空（2438 关联行经 join 后无空维度）。
        for (MuseTag tag : data.mapper(MuseTagMapper.class).list(100)) {
            assertFalse(tag.getDimension() == null || tag.getDimension().isEmpty(),
                    "标签 dimension 必须非空: " + tag.getName());
        }
    }

    /** 真机缺陷回归（CLI S6）：tagFilter 仅传单侧（include 不传 exclude 键，或反之）时，
     * 原 validatedSlots 对 null 侧直接 for-each → NPE → HTTP 500；修复后必须创建成功，
     * 且 tagFilterJson 只写非空侧（与 tagFilterJson() 序列化口径一致）。 */
    @Test void combo09TagFilterSingleSideNullIsGuarded() {
        String tagId = service.tags("local").stream()
                .filter(tag -> "外观".equals(tag.getName())).findFirst().orElseThrow().getId();
        Map<String, Object> created = service.createCombo(new MuseComboInput("单侧约束", null, List.of(
                new MuseComboInput.ComboSlotSpec("限定槽", "character",
                        new MuseComboInput.TagFilter(List.of(tagId), null), List.of(), 1))), "local");
        assertEquals("ENABLED", created.get("status"));
        @SuppressWarnings("unchecked") List<Map<String, Object>> slots = (List<Map<String, Object>>) created.get("slots");
        @SuppressWarnings("unchecked") Map<String, Object> filter = (Map<String, Object>) slots.get(0).get("tagFilter");
        assertEquals(List.of(tagId), filter.get("include"));
        assertFalse(filter.containsKey("exclude"), "未传 exclude 侧不得回显");
        List<MuseComboSlot> rows = data.mapper(MuseComboMapper.class).listSlots(String.valueOf(created.get("id")));
        assertEquals("{\"include\":[\"" + tagId + "\"]}", rows.get(0).getTagFilterJson());
        // 反向单侧（仅 exclude、include=null）同样必须放行。
        Map<String, Object> reverse = service.createCombo(new MuseComboInput("反向单侧", null, List.of(
                new MuseComboInput.ComboSlotSpec("排除槽", "character",
                        new MuseComboInput.TagFilter(null, List.of(tagId)), List.of(), 1))), "local");
        @SuppressWarnings("unchecked") List<Map<String, Object>> reverseSlots = (List<Map<String, Object>>) reverse.get("slots");
        @SuppressWarnings("unchecked") Map<String, Object> reverseFilter = (Map<String, Object>) reverseSlots.get(0).get("tagFilter");
        assertFalse(reverseFilter.containsKey("include"), "未传 include 侧不得回显");
        assertEquals(List.of(tagId), reverseFilter.get("exclude"));
    }
    @Test void combo08SlotsRoundTripWithFilterJson() {
        String tagId = service.tags("local").stream()
                .filter(tag -> "外观".equals(tag.getName())).findFirst().orElseThrow().getId();
        Map<String, Object> created = service.createCombo(new MuseComboInput("带约束", null, List.of(
                new MuseComboInput.ComboSlotSpec("遭遇者", "character",
                        new MuseComboInput.TagFilter(List.of(tagId), List.of()), List.of(), 1))), "local");
        @SuppressWarnings("unchecked") List<Map<String, Object>> slots = (List<Map<String, Object>>) created.get("slots");
        @SuppressWarnings("unchecked") Map<String, Object> filter = (Map<String, Object>) slots.get(0).get("tagFilter");
        assertEquals(List.of(tagId), filter.get("include"));
        // 槽位行直接读库验证 JSON 落列。
        List<MuseComboSlot> rows = data.mapper(MuseComboMapper.class).listSlots(String.valueOf(created.get("id")));
        assertEquals(1, rows.size());
        assertTrue(rows.get(0).getTagFilterJson().contains(tagId));
        assertNull(rows.get(0).getEntryIdsJson());
    }
}
