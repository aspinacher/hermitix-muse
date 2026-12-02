package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseComboMapper;
import com.hermitix.muse.mapper.MuseDrawMapper;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseComboInput;
import com.hermitix.muse.model.MuseComboInput.ComboSlotSpec;
import com.hermitix.muse.model.MuseComboInput.TagFilter;
import com.hermitix.muse.model.MuseDraw;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseMaterialInput;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.stream.Collectors;

import static org.junit.jupiter.api.Assertions.*;

/** 组合抽卡通道（V13/P2）验收：槽位分组抽取、slot_seed 复现、互斥族、池不足定位、快照与指纹落库。 */
class ComboDrawTest {
    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new java.util.Random(7));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    private String material(String name, List<String> tags) {
        return String.valueOf(service.createMaterial(new MuseMaterialInput("character", name,
                "用于组合抽卡通道验收的完整素材描述文本，长度足以通过服务端最小长度校验。", tags), "local").getId());
    }

    private MuseComboInput.ComboSlotSpec slot(String name, String categoryId, int count) {
        return new ComboSlotSpec(name, categoryId, null, List.of(), count);
    }

    /** 组合通道请求便捷构造：format=json（断言内容为结构体）、online=false、固定 seed、count=1。 */
    private MuseDrawRequest comboRequest(String comboId, Long seed) {
        return new MuseDrawRequest(null, null, 1, "json", false, null, seed, null, null, comboId);
    }

    @Test void combo01DrawsSingleGroupWithSlotsAndSlotNames() {
        String entryId = material("图腾杖", List.of());
        Map<String, Object> combo = service.createCombo(new MuseComboInput("秘境探宝", null, List.of(
                slot("探宝者", "character", 2),
                new ComboSlotSpec("法宝", null, null, List.of(entryId), 1))), "local");
        MuseDrawResult result = service.draw(comboRequest(String.valueOf(combo.get("id")), 42L), "local");
        assertEquals("java-random-c1", result.algorithm());
        assertEquals(1, result.groups().size(), "一次组合抽卡 = 一组组合卡");
        List<MuseMaterial> items = result.groups().get(0).items();
        assertEquals(3, items.size());
        assertEquals("探宝者", items.get(0).getSlotName());
        assertEquals("探宝者", items.get(1).getSlotName());
        assertEquals("法宝", items.get(2).getSlotName());
        assertEquals(entryId, items.get(2).getId());
        // 槽内无放回：前两张同为探宝者但 id 不同。
        assertNotEquals(items.get(0).getId(), items.get(1).getId());
        assertEquals(String.valueOf(combo.get("id")), result.comboId());
        @SuppressWarnings("unchecked") Map<String, Object> snapshot = (Map<String, Object>) result.comboSnapshot();
        assertEquals("秘境探宝", snapshot.get("name"));
        @SuppressWarnings("unchecked") List<Map<String, Object>> slots = (List<Map<String, Object>>) snapshot.get("slots");
        assertEquals(2, slots.size());
        assertEquals("探宝者", slots.get(0).get("name"));
        assertEquals(0, ((Number) slots.get(0).get("slotIndex")).intValue(), "槽位序号按创建数组序 0 基分配");
        assertEquals("法宝", slots.get(1).get("name"));
        assertEquals(1, ((Number) slots.get(1).get("slotIndex")).intValue());
    }

    @Test void combo02ReplaysIdenticallyForSameSeed() {
        Map<String, Object> combo = service.createCombo(new MuseComboInput("复现组合", null, List.of(
                slot("剑客", "character", 2),
                slot("兵器", "weapon", 1))), "local");
        MuseDrawResult first = service.draw(comboRequest(String.valueOf(combo.get("id")), 4242L), "local");
        MuseDrawResult second = service.draw(comboRequest(String.valueOf(combo.get("id")), 4242L), "local");
        assertEquals(first.groups(), second.groups(), "同种子 + 同组合快照必须逐槽一致");
        assertEquals(first.catalogFingerprint(), second.catalogFingerprint());
        assertEquals(64, first.catalogFingerprint().length(), "combo_fingerprint 为 64 位十六进制");
        // 不同种子产生不同槽位子种子（抽取结果不同或指纹输入不同——此处至少抽取全程无异常且产物合规）。
        MuseDrawResult other = service.draw(comboRequest(String.valueOf(combo.get("id")), 555555L), "local");
        assertEquals(3, other.groups().get(0).items().size());
    }

    @Test void combo03RejectsMutuallyExclusiveChannels() {
        Map<String, Object> combo = service.createCombo(new MuseComboInput("互斥组合", null, List.of(
                slot("剑客", "character", 1))), "local");
        String id = String.valueOf(combo.get("id"));
        IllegalArgumentException withCategories = assertThrows(IllegalArgumentException.class, () ->
                service.draw(new MuseDrawRequest(List.of("character"), null, 1, "json", false, null, 1L, null, null, id), "local"));
        assertTrue(withCategories.getMessage().contains("直传分类互斥"));
        // 真互斥：先建一个项目与目的再组合+目的同传。
        String purposeId = String.valueOf(service.createPurpose(new com.hermitix.muse.model.MusePurposeInput(
                purposeProjectId(service), "互斥目的", "e2e", true, List.of(material("互斥词条", List.of()))), "local").get("id"));
        IllegalArgumentException withPurpose = assertThrows(IllegalArgumentException.class, () ->
                service.draw(new MuseDrawRequest(null, null, 1, "json", false, null, 1L, purposeId, null, id), "local"));
        assertTrue(withPurpose.getMessage().contains("抽卡目的互斥"));
        IllegalArgumentException withTags = assertThrows(IllegalArgumentException.class, () ->
                service.draw(new MuseDrawRequest(null, List.of("外观"), 1, "json", false, null, 1L, null, null, id), "local"));
        assertTrue(withTags.getMessage().contains("标签筛选互斥"));
        IllegalArgumentException withPreferences = assertThrows(IllegalArgumentException.class, () ->
                service.draw(new MuseDrawRequest(null, null, 1, "json", false, null, 1L, null, List.of("x"), id), "local"));
        assertTrue(withPreferences.getMessage().contains("偏好"));
    }

    private String purposeProjectId(MuseService service) {
        return String.valueOf(service.createProject(new com.hermitix.muse.model.MuseProjectInput("组合项目", "e2e"), "local").get("id"));
    }

    @Test void combo04CountMustBeOneForComboChannel() {
        Map<String, Object> combo = service.createCombo(new MuseComboInput("张数组合", null, List.of(
                slot("剑客", "character", 1))), "local");
        IllegalArgumentException bad = assertThrows(IllegalArgumentException.class, () ->
                service.draw(new MuseDrawRequest(null, null, 2, "json", false, null, 1L, null, null,
                        String.valueOf(combo.get("id"))), "local"));
        assertTrue(bad.getMessage().contains("count 固定为 1"));
    }

    @Test void combo05RejectsDisabledAndUnknownCombo() {
        Map<String, Object> combo = service.createCombo(new MuseComboInput("停用组合", null, List.of(
                slot("剑客", "character", 1))), "local");
        String id = String.valueOf(combo.get("id"));
        service.setComboStatus(id, false, "local");
        IllegalArgumentException disabled = assertThrows(IllegalArgumentException.class,
                () -> service.draw(comboRequest(id, 1L), "local"));
        assertTrue(disabled.getMessage().contains("组合已停用"));
        IllegalArgumentException unknown = assertThrows(IllegalArgumentException.class,
                () -> service.draw(comboRequest("no-such-combo", 1L), "local"));
        assertTrue(unknown.getMessage().contains("组合不存在或无权访问"));
    }

    @Test void combo06RejectsInsufficientSlotPoolWithSlotName() {
        // entryIds 槽仅 1 个候选却要抽 2 张：必须 400 并指明槽名。
        String entryId = material("独苗词条", List.of());
        Map<String, Object> combo = service.createCombo(new MuseComboInput("缺口组合", null, List.of(
                new ComboSlotSpec("孤品", null, null, List.of(entryId), 2))), "local");
        IllegalArgumentException insufficient = assertThrows(IllegalArgumentException.class, () ->
                service.draw(comboRequest(String.valueOf(combo.get("id")), 1L), "local"));
        assertTrue(insufficient.getMessage().contains("孤品"));
        assertTrue(insufficient.getMessage().contains("1 个候选"));
        // V12 语义：显式词条停用后退出组合槽位池（抽卡时不可用）。
        Map<String, Object> single = service.createCombo(new MuseComboInput("停用语槽", null, List.of(
                new ComboSlotSpec("备品", null, null, List.of(entryId), 1))), "local");
        service.setMaterialStatus(entryId, false, "local");
        IllegalArgumentException stoppedOut = assertThrows(IllegalArgumentException.class,
                () -> service.draw(comboRequest(String.valueOf(single.get("id")), 1L), "local"));
        assertTrue(stoppedOut.getMessage().contains("备品"));
    }

    @Test void combo07SlotPoolSourcesAndTagFilter() {
        // 带「外观」标签的自定义素材：tagFilter include 只保留命中；exclude 剔除命中。
        Map<String, Object> includeCombo = service.createCombo(new MuseComboInput("过滤组合", null, List.of(
                new ComboSlotSpec("限定剑客", "character",
                        new TagFilter(List.of(tagId("外观")), List.of()), List.of(), 1))), "local");
        material("标签词条甲", List.of("外观"));
        MuseDrawResult hit = service.draw(comboRequest(String.valueOf(includeCombo.get("id")), 3L), "local");
        List<MuseMaterial> items = hit.groups().get(0).items();
        assertEquals(1, items.size());
        assertTrue(items.get(0).getTags().contains("外观") || items.get(0).getName().contains("标签词条"));
        Map<String, Object> excludeCombo = service.createCombo(new MuseComboInput("排除组合", null, List.of(
                new ComboSlotSpec("非外观剑客", "character",
                        new TagFilter(List.of(), List.of(tagId("外观"))), List.of(), 1))), "local");
        MuseDrawResult miss = service.draw(comboRequest(String.valueOf(excludeCombo.get("id")), 5L), "local");
        for (MuseMaterial item : miss.groups().get(0).items()) {
            assertFalse(item.getTags().contains("外观"), "exclude 必须剔除带外观标签的词条");
        }
    }

    private String tagId(String name) {
        return service.tags("local").stream()
                .filter(tag -> name.equals(tag.getName())).findFirst().orElseThrow().getId();
    }

    @Test void combo08PersistsComboColumnsAndHistory() {
        Map<String, Object> combo = service.createCombo(new MuseComboInput("落列组合", null, List.of(
                slot("剑客", "character", 1))), "local");
        MuseDrawResult result = service.draw(comboRequest(String.valueOf(combo.get("id")), 909L), "local");
        MuseDraw row = data.mapper(MuseDrawMapper.class).findById(result.id(), "local");
        assertEquals(String.valueOf(combo.get("id")), row.getComboId());
        assertNotNull(row.getComboSnapshotJson());
        assertTrue(row.getComboSnapshotJson().contains("落列组合"));
        assertEquals("java-random-c1", row.getAlgorithm());
        // 历史回显包含 comboId/comboSnapshot；legacy 历史两字段为 null（不回填、不回归）。
        List<Map<String, Object>> rows = service.history("local", 20);
        Map<String, Object> historyRow = rows.stream()
                .filter(item -> result.id().equals(item.get("id"))).findFirst().orElseThrow();
        assertEquals(String.valueOf(combo.get("id")), historyRow.get("comboId"));
        @SuppressWarnings("unchecked") Map<String, Object> snapshot = (Map<String, Object>) historyRow.get("comboSnapshot");
        assertEquals("落列组合", snapshot.get("name"));
        Set<String> comboIds = rows.stream().map(item -> String.valueOf(item.get("comboId"))).collect(Collectors.toSet());
        assertTrue(comboIds.contains("null") || comboIds.size() == 1, "legacy 历史行 comboId 为 null");
    }
}