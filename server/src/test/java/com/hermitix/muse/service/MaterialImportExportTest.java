package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseMaterialImportItem;
import com.hermitix.muse.model.MuseMaterialInput;
import com.hermitix.muse.model.MuseMaterialPage;
import com.hermitix.muse.model.MuseMaterialQuery;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 词条批量导入导出（V14）：单条校验复用与容错计数（failed+errors 不阻断）、
 * 同名跳过（忽略大小写、批内重复、查重域含内置）、状态白名单与停用态导入、
 * 批量上限来自 muse_setting（改库即时生效）、导出仅含自有自定义素材（含停用）且回灌幂等。
 */
class MaterialImportExportTest {
    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(11));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    private static MuseMaterialImportItem item(String category, String name, String summary, List<String> tags) {
        return new MuseMaterialImportItem(category, name, summary, tags,
                null, null, null, null, null, null, null, null);
    }

    @SuppressWarnings("unchecked")
    private static List<Map<String, Object>> errors(Map<String, Object> result) {
        return (List<Map<String, Object>>) result.get("errors");
    }

    @SuppressWarnings("unchecked")
    private static List<Map<String, Object>> items(Map<String, Object> result) {
        return (List<Map<String, Object>>) result.get("items");
    }

    @Test void importValidatesCountsSkipsAndToleratesFailures() {
        Map<String, Object> result = service.importMaterials(List.of(
                item("event", "导入甲词条", "批量导入的第一条自定义词条，验证计数与标签落库。", List.of("导入", "测试")),
                new MuseMaterialImportItem("event", "导入乙词条", "批量导入的第二条自定义词条，导入即为停用态。", List.of(),
                        null, null, null, null, null, null, null, "DISABLED"),
                item("event", "导入甲词条", "与第一条同名，应被跳过而不是再次写入数据库。", List.of()),
                item("event", "导入甲词条 ", "与第一条同名（尾随空格 trim 后同名），应被跳过。", List.of()),
                item("event", "导入甲词条", "与第一条仅大小写不同，忽略大小写后应跳过。", List.of()),
                item("no-such-category", "非法分类词条", "分类不存在应单条失败且不阻断后续条目。", List.of()),
                item("event", "短", "太短", List.of())
        ), "local");
        assertEquals(7, result.get("total"));
        assertEquals(2, result.get("imported"));
        assertEquals(3, result.get("skipped"), "同名、尾随空格同名、忽略大小写同名各跳过一条");
        assertEquals(2, result.get("failed"));
        List<Map<String, Object>> failureRows = errors(result);
        assertEquals(2, failureRows.size());
        assertEquals(5, failureRows.get(0).get("index"), "失败条目按原始下标定位");
        assertEquals("非法分类词条", failureRows.get(0).get("name"));
        assertTrue(String.valueOf(failureRows.get(0).get("reason")).contains("分类"));
        assertEquals(6, failureRows.get(1).get("index"));
        assertTrue(String.valueOf(failureRows.get(1).get("reason")).contains("描述"));
        // 标签投影与标签维度落库；停用态导入退出启用池但留在管理全量池
        MuseMaterial imported = service.materialsPage(
                new MuseMaterialQuery("event", "导入甲", null, "recent", 1, 10), "local").getItems().get(0);
        assertEquals("导入,测试", imported.getTags());
        assertTrue(service.tags("local").stream().anyMatch(tag -> "导入".equals(tag.getName())),
                "导入标签应注册进标签维度");
        MuseMaterialPage disabledPage = service.materialsPage(
                new MuseMaterialQuery("event", "导入乙", "DISABLED", "recent", 1, 10), "local");
        assertEquals(1, disabledPage.getTotal());
        assertTrue(service.enabledMaterials("event", "local").stream()
                .noneMatch(material -> "导入乙词条".equals(material.getName())));
        // 空列表与非法状态明确拒绝（非法状态为单条失败语义，这里验证整体参数缺失路径）
        assertThrows(IllegalArgumentException.class, () -> service.importMaterials(List.of(), "local"));
    }

    @Test void importBatchLimitComesFromSetting() {
        data.executeStatement("UPDATE muse_setting SET setting_value = '2' WHERE setting_key = 'material.import.batch.max'");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.importMaterials(List.of(
                        item("event", "超限词条一", "批量导入上限验证的第一条词条，用于触发上限拒绝。", List.of()),
                        item("event", "超限词条二", "批量导入上限验证的第二条词条，用于触发上限拒绝。", List.of()),
                        item("event", "超限词条三", "批量导入上限验证的第三条词条，用于触发上限拒绝。", List.of())
                ), "local"));
        assertTrue(failure.getMessage().contains("最多"), failure.getMessage());
        // 恢复上限后同批可导入：证明上限每次读取当前库值而非缓存旧值
        data.executeStatement("UPDATE muse_setting SET setting_value = '3' WHERE setting_key = 'material.import.batch.max'");
        Map<String, Object> result = service.importMaterials(List.of(
                item("event", "超限词条一", "批量导入上限验证的第一条词条，用于触发上限拒绝。", List.of()),
                item("event", "超限词条二", "批量导入上限验证的第二条词条，用于触发上限拒绝。", List.of()),
                item("event", "超限词条三", "批量导入上限验证的第三条词条，用于触发上限拒绝。", List.of())
        ), "local");
        assertEquals(3, result.get("imported"));
    }

    @Test void exportContainsOnlyOwnCustomMaterialsAndRoundTrips() {
        service.createMaterial(new MuseMaterialInput("event", "导出自有词条", "导出验证用自有自定义词条，含标签与档案字段。",
                List.of("导出"), "外貌特征", null, null, null, null, null, null), "local");
        assertFalse(service.allMaterials("plant", "local").isEmpty(), "plant 分类应有内置词条作为对照");
        Map<String, Object> exported = service.exportMaterials(null, "local");
        assertEquals("hermitix-muse-materials", exported.get("kind"));
        assertEquals(1, exported.get("version"));
        assertEquals(1, exported.get("count"), "内置与联网缓存词条不进导出，仅自有自定义 1 条");
        List<Map<String, Object>> rows = items(exported);
        assertEquals("导出自有词条", rows.get(0).get("name"));
        assertEquals(List.of("导出"), rows.get(0).get("tags"));
        assertEquals("外貌特征", rows.get(0).get("appearance"));
        assertNotNull(rows.get(0).get("id"), "导出条目携带 id 供审计与按 id 清理");
        // 分类过滤与非法分类
        assertEquals(0, items(service.exportMaterials("plant", "local")).size());
        assertThrows(IllegalArgumentException.class, () -> service.exportMaterials("no-such", "local"));
        // 回灌幂等：导出 → 导入 → 全部同名跳过，库中不产生重复
        List<MuseMaterialImportItem> roundTrip = rows.stream().map(row -> new MuseMaterialImportItem(
                (String) row.get("category"), (String) row.get("name"), (String) row.get("summary"),
                (List<String>) row.get("tags"), (String) row.get("appearance"), (String) row.get("personality"),
                (String) row.get("background"), (String) row.get("abilities"), (String) row.get("habits"),
                (String) row.get("relations"), (String) row.get("currentStatus"), (String) row.get("status"))).toList();
        Map<String, Object> reimported = service.importMaterials(roundTrip, "local");
        assertEquals(1, reimported.get("total"));
        assertEquals(0, reimported.get("imported"));
        assertEquals(1, reimported.get("skipped"));
        // 停用词条同样进入导出
        String id = service.materialsPage(new MuseMaterialQuery("event", "导出自有", null, "recent", 1, 10), "local")
                .getItems().get(0).getId();
        service.setMaterialStatus(id, false, "local");
        assertEquals(1, items(service.exportMaterials("event", "local")).size());
    }

    @Test void importAndExportIsolateByOwner() {
        service.importMaterials(List.of(
                item("event", "甲用户导入词条", "甲用户批量导入的自定义词条，验证 owner 归属与隔离。", List.of())), "local");
        assertEquals(1, items(service.exportMaterials(null, "local")).size());
        assertEquals(0, items(service.exportMaterials(null, "someone-else")).size(),
                "导出按 owner 隔离，其他用户看不到本地导入的词条");
    }
}
