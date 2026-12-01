package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MusePurposeInput;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.*;

/** 抽卡目的自定义配置：校验链 + 词条组合作为抽卡条件 + 历史快照 + legacy 零退化。 */
class PurposeTest {
    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(42));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    private List<String> termIds(String category, int count) {
        return service.allMaterials(category, "local").stream()
                .filter(item -> "builtin".equals(item.getSource()))
                .limit(count).map(MuseMaterial::getId).toList();
    }

    private Map<String, Object> create(String name, List<String> ids) {
        return service.createPurpose(new MusePurposeInput(name, "测试目的", true, ids), "local");
    }

    @Test void createPurposeRequiresAtLeastOneTerm() {
        assertThrows(IllegalArgumentException.class, () -> create("空组合", List.of()));
        assertThrows(IllegalArgumentException.class, () -> service.createPurpose(
                new MusePurposeInput("空组合", null, null, null), "local"));
        assertTrue(service.purposes("local").isEmpty());
    }

    @Test void createPurposeRejectsDuplicateTerms() {
        String id = termIds("character", 1).get(0);
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> create("重复词条", List.of(id, id)));
        assertTrue(failure.getMessage().contains("重复"), failure.getMessage());
    }

    @Test void createPurposeRejectsUnknownTerm() {
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> create("未知词条", List.of("not-exist-id")));
        assertTrue(failure.getMessage().contains("不存在"), failure.getMessage());
    }

    @Test void purposeNameIsUniqueWithinOwner() {
        create("同一目的", termIds("character", 2));
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> create("同一目的", termIds("weapon", 2)));
        assertTrue(failure.getMessage().contains("已存在"), failure.getMessage());
    }

    @Test void termCompositionIsTheDrawCondition() {
        List<String> characterTerms = termIds("character", 4);
        List<String> weaponTerms = termIds("weapon", 3);
        List<String> combined = new java.util.ArrayList<>(characterTerms);
        combined.addAll(weaponTerms);
        Map<String, Object> purpose = create("反派与兵器", combined);
        String purposeId = String.valueOf(purpose.get("id"));
        assertEquals(7, ((List<?>) purpose.get("termIds")).size());

        MuseDrawResult result = service.draw(new MuseDrawRequest(
                null, 3, "json", false, null, 20261201L, purposeId), "local");
        assertEquals(3, result.groups().size());
        java.util.Set<String> expected = new java.util.HashSet<>(combined);
        for (var group : result.groups()) {
            assertEquals(2, group.items().size(), "每轮从目的涉及的两个分类各抽一张");
            for (var item : group.items()) {
                assertTrue(expected.contains(item.getId()), "结果必须来自目的词条组合: " + item.getId());
            }
        }
        Map<String, Object> history = service.historyItem(result.id(), "local");
        assertEquals(purposeId, history.get("purposeId"));
        assertNotNull(history.get("purposeSnapshot"));
    }

    @Test void purposeAndCategoriesAreMutuallyExclusive() {
        Map<String, Object> purpose = create("仅人物", termIds("character", 2));
        String purposeId = String.valueOf(purpose.get("id"));
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.draw(new MuseDrawRequest(List.of("weapon"), 1, "json", false, null, 1L, purposeId), "local"));
        assertTrue(failure.getMessage().contains("不能同时"), failure.getMessage());
    }

    @Test void disabledPurposeCannotDraw() {
        Map<String, Object> purpose = create("停用目的", termIds("character", 2));
        String purposeId = String.valueOf(purpose.get("id"));
        service.updatePurpose(purposeId, new MusePurposeInput("停用目的", null, false, termIds("character", 2)), "local");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.draw(new MuseDrawRequest(null, 1, "json", false, null, 1L, purposeId), "local"));
        assertTrue(failure.getMessage().contains("停用"), failure.getMessage());
    }

    @Test void updateAndDeletePurpose() {
        Map<String, Object> purpose = create("可更新目的", termIds("character", 2));
        String purposeId = String.valueOf(purpose.get("id"));
        Map<String, Object> updated = service.updatePurpose(purposeId,
                new MusePurposeInput("改名目的", "新说明", true, termIds("weapon", 3)), "local");
        assertEquals("改名目的", updated.get("name"));
        assertEquals(3, ((List<?>) updated.get("termIds")).size());
        service.deletePurpose(purposeId, "local");
        assertTrue(service.purposes("local").isEmpty());
    }

    @Test void legacyDrawKeepsWorkingWithoutPurpose() {
        MuseDrawResult result = service.draw(new MuseDrawRequest(
                List.of("character"), 2, "json", false, null, 777L, null), "local");
        assertEquals(2, result.groups().size());
        assertNull(result.id() == null ? "x" : ((Map<?, ?>) service.historyItem(result.id(), "local")).get("purposeId"));
    }
}
