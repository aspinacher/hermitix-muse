package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseMaterialInput;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 档案字段单条长度上限（V16）：上限来自 muse_setting 的 material.archive.field.max.length，
 * 库为单一事实源（QLT-03/DAT-04：改库即时生效）。
 *
 * 此前上限是 Java 常量，且在 MuseMaterialAdmin 与 MuseGenerationService **各存一份 500**——
 * 改库无效 + 两处可能漂移（同一概念多处存储）。V16 后两处共用同一设置键。
 */
class ArchiveFieldMaxLengthTest {
    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(42));
    }

    @AfterEach void tearDown() {
        service.close();
        data.close();
    }

    private MuseMaterialInput input(String appearance) {
        return new MuseMaterialInput("character", "上限测试词条", "用于验证档案字段长度上限的摘要，长度足够通过描述下限校验。",
                List.of(), appearance, null, null, null, null, null, null);
    }

    /** 正例：改库后上限即时生效（同一服务实例内，无需重启）。 */
    @Test void archiveFieldLimitFollowsDatabaseSetting() {
        // 库值调小到 10 ⇒ 10 字符通过、11 字符被拒（此前写死 500，改库完全无效）。
        data.executeStatement("UPDATE muse_setting SET setting_value = '10' WHERE setting_key = 'material.archive.field.max.length'");

        assertDoesNotThrow(() -> service.createMaterial(input("1234567890"), "local"),
                "10 字符应在上限 10 内被接受");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.createMaterial(input("12345678901"), "local"),
                "11 字符应被拒绝（改库后上限即时生效）");
        assertTrue(failure.getMessage().contains("10"), "错误信息应说明当前上限：" + failure.getMessage());
    }

    /** 反例：缺键时显式失败（与全局缺键口径一致）——不静默兜底成 500 假装成库配置。 */
    @Test void missingSettingFailsExplicitlyInsteadOfFallingBack() {
        data.executeStatement("DELETE FROM muse_setting WHERE setting_key = 'material.archive.field.max.length'");

        IllegalStateException failure = assertThrows(IllegalStateException.class,
                () -> service.createMaterial(input("短"), "local"),
                "缺键必须显式失败（口径：业务设置缺失即报错，不静默兜底）");
        assertTrue(failure.getMessage().contains("material.archive.field.max.length"),
                "错误信息应指名缺失的设置键：" + failure.getMessage());
    }

    /** 正例：上限只作用于档案字段，不影响描述等其他字段的独立上限。 */
    @Test void archiveLimitDoesNotAffectOtherFields() {
        data.executeStatement("UPDATE muse_setting SET setting_value = '5' WHERE setting_key = 'material.archive.field.max.length'");

        // 描述 20 字（material.summary.min.length 下限）不受档案上限 5 影响。
        assertDoesNotThrow(() -> service.createMaterial(input("12345"), "local"),
                "档案恰在上限内 + 描述独立上限，应通过");
    }
}
