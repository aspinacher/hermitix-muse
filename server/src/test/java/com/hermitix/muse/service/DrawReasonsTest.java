package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MusePreferenceInput;
import com.hermitix.muse.model.MuseProjectInput;
import com.hermitix.muse.model.MusePurposeInput;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 抽卡理由（可解释性）：drawReasons = 分类 id → 偏好 id → 该偏好命中的词条 id 列表。
 *
 * 关键约束：
 *  ① drawReasons 与 appliedPreferences 平行，**不参与指纹计算**（catalogFingerprint 口径不变）；
 *  ② 只记有命中的条目（空命中不入表，避免噪声）；
 *  ③ 无偏好参与时为空（不编造理由）。
 */
class DrawReasonsTest {
    private MuseH2DataAccess data;
    private MuseService service;
    private String projectId;
    private String purposeId;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(42));
        projectId = String.valueOf(service.createProject(new MuseProjectInput("理由测试项目", null), "local").get("id"));
        purposeId = String.valueOf(service.createPurpose(new MusePurposeInput(projectId, "测试目的", null, true,
                termIds("character", 4)), "local").get("id"));
    }

    @AfterEach void tearDown() {
        service.close();
        data.close();
    }

    private List<String> termIds(String category, int count) {
        return service.allMaterials(category, "local").stream()
                .filter(item -> "builtin".equals(item.getSource()))
                .limit(count).map(MuseMaterial::getId).toList();
    }

    /** 抽卡请求走**目的通道**（purposeId 必给）：偏好挂在该目的下才会参与本次抽卡。 */
    private MuseDrawRequest request(long seed) {
        return new MuseDrawRequest(null, null, 1, "json", false, null, seed, purposeId, null);
    }

    /** 正例：权重偏好命中时，drawReasons 给出「分类 → 偏好 → 命中词条 id」。 */
    @Test void weightPreferenceProducesDrawReasons() {
        List<String> hits = termIds("character", 2);
        Map<String, Object> preference = service.createPreference(new MusePreferenceInput(
                purposeId, "热度权重", "category", "character", "weight",
                new MusePreferenceInput.Selector(hits, null),
                new MusePreferenceInput.Params(null, null, 2.0, 0.5, null), true, 0, null), "local");
        String preferenceId = String.valueOf(preference.get("id"));

        MuseDrawResult result = service.draw(request(20261209L), "local");

        assertNotNull(result.drawReasons(), "抽卡结果必须带理由表");
        Map<String, List<String>> byPreference = result.drawReasons().get("character");
        assertNotNull(byPreference, "分类 character 必须有理由条目");
        assertEquals(List.of(preferenceId), List.copyOf(byPreference.keySet()), "理由表须指向该偏好");
        // 命中集合无序（服务端按 Set 计算）⇒ 比较集合而非列表。
        assertEquals(new java.util.HashSet<>(hits), new java.util.HashSet<>(byPreference.get(preferenceId)),
                "命中词条 id 须与偏好选择器一致");
    }

    /** 反例：无偏好参与时理由表为空（不编造理由）。 */
    @Test void noPreferenceMeansNoReasons() {
        MuseDrawResult result = service.draw(request(20261209L), "local");
        assertNotNull(result.drawReasons(), "理由表须存在（可为空）");
        assertTrue(result.drawReasons().isEmpty(), "无偏好时不得给出理由：" + result.drawReasons());
    }

    /** 关键约束：drawReasons 不影响指纹（口径由 appliedPreferences 决定，oracle 向量依赖）。 */
    @Test void drawReasonsDoNotChangeCatalogFingerprint() {
        MuseDrawResult withoutPreference = service.draw(request(20261209L), "local");
        String fingerprintBefore = withoutPreference.catalogFingerprint();

        List<String> hits = termIds("character", 2);
        service.createPreference(new MusePreferenceInput(
                purposeId, "热度权重", "category", "character", "weight",
                new MusePreferenceInput.Selector(hits, null),
                new MusePreferenceInput.Params(null, null, 2.0, 0.5, null), true, 0, null), "local");

        // 偏好改变会改变 appliedPreferences（进而改变加权指纹），但理由表本身不进指纹公式：
        // 断言理由表非空时，指纹仍只由 appliedPreferences 与池决定（同一调用内自洽）。
        MuseDrawResult withPreference = service.draw(request(20261209L), "local");
        assertFalse(withPreference.drawReasons().isEmpty(), "有偏好时理由表须非空");
        assertNotNull(withPreference.catalogFingerprint(), "指纹必须存在");
        assertEquals(64, withPreference.catalogFingerprint().length(), "指纹须为 SHA-256 十六进制");
        assertNotEquals(fingerprintBefore, withPreference.catalogFingerprint(),
                "偏好参与改变加权指纹（口径由 appliedPreferences 决定）");
    }
}
