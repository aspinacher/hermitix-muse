package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseDrawRequest;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.*;

/** 数据库驱动的运行时配置行为：缺失、类型错误、越界必须报可读错误；改库后行为立即变化，无需改代码。 */
class MuseRuntimeCatalogTest {
    private MuseH2DataAccess data;
    private MuseService service;
    private MuseRuntimeCatalog catalog;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(1));
        catalog = new MuseRuntimeCatalog(data);
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    @Test void settingsRoundTripAndExposeBootstrapSnapshot() {
        assertEquals(20, catalog.settingInt("draw.count.max"));
        assertEquals(8, catalog.settingInt("draw.categories.max"));
        Map<String, Long> snapshot = catalog.settings();
        assertEquals(38, snapshot.size(), "V7 目的 4 键 + V8 项目 3 键 + V9 偏好 9 键 + V11 标签 2 键 + V12 分页 2 键 + V14 导入上限 1 键 + V16 档案字段上限 1 键 + V17 拒绝关闭宽限 1 键（V15 下线组合 5 键后）");
        assertEquals(2_000_000L, snapshot.get("http.max.request.body"));
        Map<String, Object> bootstrap = service.bootstrap("local");
        assertEquals(12, ((List<?>) bootstrap.get("categories")).size());
        @SuppressWarnings("unchecked") Map<String, Long> settings = (Map<String, Long>) bootstrap.get("settings");
        assertEquals(20L, settings.get("draw.count.max"));
    }

    @Test void missingSettingFailsWithReadableErrorInsteadOfSilentDefault() {
        data.executeStatement("DELETE FROM muse_setting WHERE setting_key = 'draw.count.max'");
        IllegalStateException failure = assertThrows(IllegalStateException.class, () -> service.draw(
                new MuseDrawRequest(List.of("plant"), null, 1, "text", false, null, null, null, null), "local"));
        assertTrue(failure.getMessage().contains("业务配置缺失") && failure.getMessage().contains("draw.count.max"),
                failure.getMessage());
    }

    @Test void malformedSettingValueFailsWithReadableError() {
        data.executeStatement("UPDATE muse_setting SET setting_value = 'abc' WHERE setting_key = 'draw.count.max'");
        IllegalStateException failure = assertThrows(IllegalStateException.class, () -> catalog.settingInt("draw.count.max"));
        assertTrue(failure.getMessage().contains("不是合法整数"), failure.getMessage());
    }

    @Test void wrongSettingTypeFailsWithReadableError() {
        data.executeStatement("UPDATE muse_setting SET value_type = 'text' WHERE setting_key = 'draw.count.max'");
        IllegalStateException failure = assertThrows(IllegalStateException.class, () -> catalog.settingInt("draw.count.max"));
        assertTrue(failure.getMessage().contains("类型错误"), failure.getMessage());
    }

    @Test void outOfRangeSettingFailsWithReadableError() {
        data.executeStatement("UPDATE muse_setting SET setting_value = '999' WHERE setting_key = 'draw.count.max'");
        IllegalStateException failure = assertThrows(IllegalStateException.class, () -> catalog.settingInt("draw.count.max"));
        assertTrue(failure.getMessage().contains("超出许可范围"), failure.getMessage());
    }

    @Test void editingSettingChangesBehaviourWithoutCodeChange() {
        assertTrue(service.draw(new MuseDrawRequest(List.of("plant"), null, 6, "text", false, null, null, null, null), "local").groups().size() == 6);
        data.executeStatement("UPDATE muse_setting SET setting_value = '5' WHERE setting_key = 'draw.count.max'");
        IllegalArgumentException capped = assertThrows(IllegalArgumentException.class, () -> service.draw(
                new MuseDrawRequest(List.of("plant"), null, 6, "text", false, null, null, null, null), "local"));
        assertTrue(capped.getMessage().contains("1～5"), capped.getMessage());
        // 分类选择上限同理
        data.executeStatement("UPDATE muse_setting SET setting_value = '2' WHERE setting_key = 'draw.categories.max'");
        assertThrows(IllegalArgumentException.class, () -> service.draw(
                new MuseDrawRequest(List.of("plant", "animal", "weapon"), null, 1, "text", false, null, null, null, null), "local"));
    }

    @Test void unknownOrDisabledCategoryIsRejected() {
        IllegalArgumentException unknown = assertThrows(IllegalArgumentException.class, () -> catalog.category("no-such"));
        assertTrue(unknown.getMessage().contains("未知素材分类"));
        data.executeStatement("UPDATE muse_category SET enabled = FALSE WHERE id = 'plant'");
        assertThrows(IllegalArgumentException.class, () -> catalog.category("plant"));
        assertEquals(11, service.categories().size(), "停用分类不应出现在分类列表");
    }
}
