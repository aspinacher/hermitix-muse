package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseMaterialInput;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.*;

class MuseManagementTest {
    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(7));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    @Test void customMaterialsCrudAndOwnerIsolation() {
        MuseMaterial created = service.createMaterial(new MuseMaterialInput("character", "雾港修表匠",
                "他能修复被时间损坏的机械，却必须用自己的记忆支付每次修理的代价。", List.of("自定义", "港口")), "local");
        assertEquals("custom", created.getSource());
        assertEquals("local", created.getOwnerUserId());
        assertTrue(service.materials("character", "雾港", 50, "local").stream().anyMatch(m -> m.getId().equals(created.getId())));
        assertFalse(service.materials("character", "雾港", 50, "other").stream().anyMatch(m -> m.getId().equals(created.getId())));

        MuseMaterial updated = service.updateMaterial(created.getId(), new MuseMaterialInput("character", "雾港钟表匠",
                "他修理被时间损坏的机械，也在每次修理后失去一段与自己有关的记忆。", List.of("自定义", "修改")), "local");
        assertEquals("雾港钟表匠", updated.getName());
        assertThrows(IllegalArgumentException.class, () -> service.createMaterial(new MuseMaterialInput("character", "雾港钟表匠",
                "另一个足够长的素材描述，用来验证同一所有者不能创建重复名称。", List.of()), "local"));
        assertThrows(IllegalArgumentException.class, () -> service.updateMaterial(created.getId(), new MuseMaterialInput("character", "越权修改",
                "其他用户不能修改这条素材，即使知道素材标识和全部字段。", List.of()), "other"));
        assertThrows(IllegalArgumentException.class, () -> service.deleteMaterial(created.getId(), "other"));
        service.deleteMaterial(created.getId(), "local");
        assertFalse(service.materials("character", "雾港", 50, "local").stream().anyMatch(m -> m.getId().equals(created.getId())));
    }

    @Test void historyCanFavoriteNoteFilterAndDelete() {
        MuseDrawResult draw = service.draw(new MuseDrawRequest(List.of("event"), 1, "markdown", false, null, 99L), "local");
        Map<String, Object> updated = service.updateHistory(draw.id(), "local", true, "保留用于第四章");
        assertEquals(true, updated.get("favorite"));
        assertEquals("保留用于第四章", updated.get("note"));
        assertEquals(1, service.history("local", 20, true).size());
        assertEquals(0, service.history("local", 20, false).size() - 1);
        service.deleteHistory(draw.id(), "local");
        assertEquals(0, service.history("local", 20).size());
        assertThrows(IllegalArgumentException.class, () -> service.updateHistory(draw.id(), "local", true, null));
    }

    @Test void historyPatchFieldsAreIndependent() {
        MuseDrawResult draw = service.draw(new MuseDrawRequest(List.of("event"), 1, "markdown", false, null, 55L), "local");
        service.updateHistory(draw.id(), "local", true, "先收藏");
        Map<String, Object> noteOnly = service.updateHistory(draw.id(), "local", null, "改成新备注");
        assertEquals(true, noteOnly.get("favorite"));
        assertEquals("改成新备注", noteOnly.get("note"));
        Map<String, Object> favoriteOnly = service.updateHistory(draw.id(), "local", false, null);
        assertEquals(false, favoriteOnly.get("favorite"));
        assertEquals("改成新备注", favoriteOnly.get("note"));
        Map<String, Object> cleared = service.updateHistory(draw.id(), "local", null, "   ");
        assertNull(cleared.get("note"));
        assertEquals(0, service.history("local", 20, true).size());
    }

    @Test void drawMetadataTracksAlgorithmAndCatalogFingerprint() {
        MuseDrawRequest request = new MuseDrawRequest(List.of("character", "weapon"), 3, "json", false, null, 123L);
        MuseDrawResult first = service.draw(request, "local");
        MuseDrawResult second = service.draw(request, "local");
        assertEquals("java-random-v1", first.algorithm());
        assertEquals(64, first.catalogFingerprint().length());
        assertEquals(first.catalogFingerprint(), second.catalogFingerprint());
        assertEquals(first.catalogFingerprint(), service.history("local", 1).get(0).get("catalogFingerprint"));
        service.createMaterial(new MuseMaterialInput("character", "新增素材角色",
                "这条自定义素材会改变角色分类的素材池指纹，从而解释结果差异。", List.of("测试")), "local");
        MuseDrawResult changed = service.draw(request, "local");
        assertNotEquals(first.catalogFingerprint(), changed.catalogFingerprint());
        assertEquals(first.algorithm(), changed.algorithm());
    }
}
