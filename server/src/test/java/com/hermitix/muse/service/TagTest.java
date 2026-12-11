package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterialInput;
import com.hermitix.muse.model.MusePurposeInput;
import com.hermitix.muse.model.MuseProjectInput;
import com.hermitix.muse.model.MuseTag;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.stream.IntStream;

import static org.junit.jupiter.api.Assertions.*;

/** 结构化标签与档案字段数据化（V11）领域验收。 */
class TagTest {
    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new java.util.Random(7));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    private MuseTag tag(String name) { return service.createTag(name, "local"); }

    /** 便捷素材：summary 长度需过校验，故用足量描述文本；默认归属 character 分类、local 所有者。 */
    private String material(String name, List<String> tags) {
        return String.valueOf(service.createMaterial(new MuseMaterialInput("character", name,
                "用于标签筛选验收的完整素材描述文本，长度足以通过服务端最小长度校验。", tags), "local").getId());
    }

    private MuseDrawResult draw(List<String> tags) {
        return service.draw(new MuseDrawRequest(List.of("character"), tags, 1, "json", false, null, 42L, null, null), "local");
    }

    @Test void tag01CreateListAndValidate() {
        MuseTag created = tag("神秘");
        assertEquals("ACTIVE", created.getStatus());
        assertTrue(service.tags("local").stream().anyMatch(item -> "神秘".equals(item.getName())));
        assertThrows(IllegalArgumentException.class, () -> tag("  "));
        assertThrows(IllegalArgumentException.class, () -> tag("超".repeat(65)));
    }

    @Test void tag02DuplicateNameRejectedAcrossOwners() {
        tag("同名标签");
        // 标签是结构定义（跨所有者共享）：任何所有者视角下同名均拒绝。
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class, () -> service.createTag("同名标签", "other-user"));
        assertTrue(failure.getMessage().contains("同名"), failure.getMessage());
    }

    @Test void tag03RenameKeepsIdAndReleasesOldName() {
        MuseTag created = tag("旧名");
        String id = created.getId();
        MuseTag renamed = service.renameTag(id, "新名", "local");
        assertEquals(id, renamed.getId(), "改名后 id 不变（历史关联不漂移）");
        assertEquals("新名", renamed.getName());
        assertFalse(service.tags("local").stream().anyMatch(item -> "旧名".equals(item.getName())));
        assertNotNull(tag("旧名"), "改名释放旧名后可重建同名标签");
    }

    @Test void tag04MergeNormalizesFilterInBothDirections() {
        tag("剑器");
        MuseTag target = tag("武器");
        material("并归素材", List.of("剑器"));
        // 筛选旧名（合并前语义）：直接命中。
        assertTrue(draw(List.of("剑器")).content().contains("并归素材"));
        service.mergeTag(service.tags("local").stream().filter(item -> "剑器".equals(item.getName())).findFirst().orElseThrow().getId(),
                target.getId(), "local");
        MuseTag merged = service.tags("local").stream().filter(item -> "剑器".equals(item.getName())).findFirst().orElseThrow();
        assertEquals("MERGED", merged.getStatus());
        assertEquals(target.getId(), merged.getMergedInto());
        // 关联行不物理迁移：筛选新名要命中已并入的旧名素材（组内并集归一）。
        assertTrue(draw(List.of("武器")).content().contains("并归素材"), "筛选新名应命中旧名素材");
        assertTrue(draw(List.of("剑器")).content().contains("并归素材"), "筛选旧名应沿链归一命中");
    }

    @Test void tag05MergedTargetRejectedAndChainStillWorks() {
        MuseTag a = tag("环甲");
        MuseTag b = tag("环乙");
        service.mergeTag(a.getId(), b.getId(), "local");
        // a 已 MERGED：不可再作为合并目标；「目标必须 ACTIVE」约束下环路本无法形成，服务端防环检查为脏数据防御。
        IllegalArgumentException blocked = assertThrows(IllegalArgumentException.class, () -> service.mergeTag(b.getId(), a.getId(), "local"));
        assertTrue(blocked.getMessage().contains("合并目标"), blocked.getMessage());
        MuseTag c = tag("环丙");
        assertNotNull(service.mergeTag(c.getId(), b.getId(), "local"), "合并到存活标签仍合法");
    }

    @Test void tag06DisableBlocksFilterAndRestoreReopens() {
        MuseTag created = tag("可停用");
        material("停用素材", List.of("可停用"));
        service.disableTag(created.getId(), "local");
        IllegalArgumentException blocked = assertThrows(IllegalArgumentException.class, () -> draw(List.of("可停用")));
        assertTrue(blocked.getMessage().contains("已停用"), blocked.getMessage());
        service.restoreTag(created.getId(), "local");
        assertTrue(draw(List.of("可停用")).content().contains("停用素材"));
    }

    @Test void tag07UnknownTagFilterRejected() {
        // 反枚举：未知标签明确拒绝，不静默回全池。
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class, () -> draw(List.of("不存在的标签")));
        assertTrue(failure.getMessage().contains("标签不存在"), failure.getMessage());
    }

    @Test void tag08AndSemanticsWithEmptyIntersectionRejected() {
        tag("交集甲");
        tag("交集乙");
        material("仅甲素材", List.of("交集甲"));
        assertTrue(draw(List.of("交集甲")).content().contains("仅甲素材"));
        IllegalArgumentException empty = assertThrows(IllegalArgumentException.class, () -> draw(List.of("交集甲", "交集乙")));
        assertTrue(empty.getMessage().contains("没有交集"), empty.getMessage());
    }

    @Test void tag09ExclusiveWithPurpose() {
        String projectId = String.valueOf(service.createProject(new MuseProjectInput("标签互斥项目", null), "local").get("id"));
        List<String> terms = service.allMaterials("character", "local").stream()
                .filter(item -> "builtin".equals(item.getSource())).limit(2).map(item -> item.getId()).toList();
        Map<String, Object> purpose = service.createPurpose(new MusePurposeInput(projectId, "标签互斥目的", null, true, terms), "local");
        tag("目的互斥标签");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class, () -> service.draw(
                new MuseDrawRequest(List.of("character"), List.of("目的互斥标签"), 1, "json", false, null, 42L,
                        String.valueOf(purpose.get("id")), null), "local"));
        assertTrue(failure.getMessage().contains("不能同时使用"), failure.getMessage());
    }

    @Test void tag10FilterLimitComesFromSetting() {
        List<String> many = IntStream.rangeClosed(1, 9).mapToObj(index -> tag("上限" + index).getName()).toList();
        // draw.tags.max.count 默认 8：9 个标签在装载阶段即拒绝（上限来自 muse_setting，非硬编码）。
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class, () -> draw(many));
        assertTrue(failure.getMessage().contains("标签筛选最多"), failure.getMessage());
    }

    @Test void tag11CustomMaterialWriteAutoRegistersTags() {
        material("自动注册素材", List.of("新生标签"));
        assertTrue(service.tags("local").stream().anyMatch(item -> "新生标签".equals(item.getName())),
                "素材写入路径应自动注册未见过的标签");
        assertTrue(draw(List.of("新生标签")).content().contains("自动注册素材"));
    }

    @Test void tag12BootstrapDeliversCategoryFields() {
        Map<String, Object> bootstrap = service.bootstrap("local");
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> fields = (List<Map<String, Object>>) bootstrap.get("categoryFields");
        assertEquals(98, fields.size(), "12 分类 × 7 字段 + fiction/real 两个回退哨行 × 7");
        assertTrue(fields.stream().anyMatch(item -> "character".equals(item.get("categoryId"))
                && "appearance".equals(item.get("fieldKey")) && "外貌".equals(item.get("label"))));
        assertTrue(fields.stream().anyMatch(item -> "fiction-default".equals(item.get("categoryId"))
                && "current_status".equals(item.get("fieldKey"))));
        assertTrue(fields.stream().anyMatch(item -> "real-default".equals(item.get("categoryId"))
                && "current_status".equals(item.get("fieldKey"))));
        @SuppressWarnings("unchecked")
        Map<String, Object> settings = (Map<String, Object>) bootstrap.get("settings");
        assertEquals(8, ((Number) settings.get("draw.tags.max.count")).intValue());
        assertEquals(38, settings.size(), "V15 下线组合 5 键后（41 → 36），V16 加档案字段上限 1 键 → 37，V17 加拒绝关闭宽限 1 键 → 38");
        @SuppressWarnings("unchecked")
        Map<String, Object> tagDimensions = (Map<String, Object>) bootstrap.get("tagDimensions");
        assertEquals(12, tagDimensions.size(), "11 档案维度 + 主题（元维度「标签」），各 1 个 ACTIVE 标签");
        assertTrue(tagDimensions.containsKey("命名") && tagDimensions.containsKey("主题"),
                "档案维度与交叉维度均入字典");
    }
}
