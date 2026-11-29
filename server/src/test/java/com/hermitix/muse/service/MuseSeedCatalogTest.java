package com.hermitix.muse.service;

import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;
import org.junit.jupiter.api.Test;

import java.util.HashSet;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.*;

class MuseSeedCatalogTest {
    @Test void everyCategoryHasTwelveCompleteUniqueMaterials() {
        for (MuseCategory category : MuseCategory.values()) {
            assertEquals(12, MuseSeedCatalog.of(category).size(), category.id());
            Set<String> names = new HashSet<>();
            for (MuseMaterial item : MuseSeedCatalog.of(category)) {
                assertEquals(category.id(), item.getCategory());
                assertFalse(item.getName().isBlank());
                assertTrue(item.getSummary().length() >= 12, category.id() + " / " + item.getName());
                assertFalse(item.getSummary().contains("do-not-use"));
                assertTrue(names.add(item.getName().toLowerCase()), "重复素材: " + item.getName());
            }
        }
    }

    @Test void factualAndCulturalBoundariesDoNotBlur() {
        assertTrue(MuseSeedCatalog.of(MuseCategory.HISTORICAL_FIGURE).stream().noneMatch(item -> item.getName().equals("花木兰")),
                "文学人物不能冒充真实历史人物");
        MuseMaterial phoenix = MuseSeedCatalog.of(MuseCategory.ANIMAL).stream()
                .filter(item -> item.getName().equals("凤凰")).findFirst().orElseThrow();
        assertTrue(phoenix.getSummary().contains("祥瑞"));
        assertFalse(phoenix.getSummary().contains("焚毁后重生"));
    }
}
