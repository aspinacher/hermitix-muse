package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.mapper.MusePurposeMapper;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseProjectInput;
import com.hermitix.muse.model.MusePurposeInput;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.lang.reflect.Proxy;
import java.util.List;
import java.util.Map;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 抽卡目的写路径的事务原子性（正反例）：
 * 正例——目的 + 词条组合整体提交，组合条数与顺序与提交一致；
 * 反例——组合写入中途失败时，目的主体与原组合必须保持原值（整体替换不得留下半成品）。
 * 依据：contracts PUT /api/muse/purposes/{id}「整体替换」；
 *       《重构治理规划》P1 级「多语句写缺事务边界 → 部分提交/清空」。
 */
class PurposeTransactionTest {
    private MuseH2DataAccess data;
    private MuseService service;
    private String projectId;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(42));
        projectId = String.valueOf(service.createProject(new MuseProjectInput("事务项目", null), "local").get("id"));
    }

    @AfterEach void tearDown() { service.close(); data.close(); }

    private List<String> termIds(String category, int count) {
        return service.allMaterials(category, "local").stream()
                .filter(item -> "builtin".equals(item.getSource()))
                .limit(count).map(MuseMaterial::getId).toList();
    }

    private List<String> storedTerms(String purposeId) {
        return data.mapper(MusePurposeMapper.class).listTermIds(purposeId);
    }

    @Test void createPurposeCommitsTermsTogetherWithPurpose() {
        List<String> terms = termIds("character", 3);
        Map<String, Object> purpose = service.createPurpose(
                new MusePurposeInput(projectId, "整体创建", "说明", true, terms), "local");
        String purposeId = String.valueOf(purpose.get("id"));
        assertEquals(terms, storedTerms(purposeId), "组合必须与主体同事务提交且保持顺序");
        assertEquals(3, ((List<?>) purpose.get("termIds")).size());
    }

    @Test void failedTermWriteRollsBackPurposeAndKeepsPreviousComposition() {
        List<String> original = termIds("character", 2);
        Map<String, Object> purpose = service.createPurpose(
                new MusePurposeInput(projectId, "回滚目的", "原说明", true, original), "local");
        String purposeId = String.valueOf(purpose.get("id"));
        assertEquals(original, storedTerms(purposeId));

        // 注入：组合写入中途失败（第二条 insertTerm 抛错）——模拟并发删词条/外键失败。
        MuseService failing = new MuseService(new FailingTermRepository(data), (category, query, limit) -> List.of(), new Random(7));
        try {
            assertThrows(IllegalStateException.class, () -> failing.updatePurpose(purposeId,
                    new MusePurposeInput(projectId, "改名后", "新说明", true, termIds("weapon", 3)), "local"));
            // 反例判据：主体与组合都必须是原值——不得出现「主体已改名、组合已被清空」的破坏状态。
            Map<String, Object> after = failing.purposes("local").stream()
                    .filter(item -> purposeId.equals(item.get("id"))).findFirst().orElseThrow();
            assertEquals("回滚目的", after.get("name"), "失败后主体名称必须回滚为原值");
            assertEquals(original, storedTerms(purposeId), "失败后原组合必须完整保留");
        } finally {
            failing.close();
        }
    }

    /** 只在「写组合」路径失败的仓库替身：insertTerm 第二条起抛错，其余方法透传真实 H2 库。 */
    private static final class FailingTermRepository implements MuseRepository {
        private final MuseH2DataAccess delegate;
        private int termWrites;

        FailingTermRepository(MuseH2DataAccess delegate) { this.delegate = delegate; }

        @Override @SuppressWarnings("unchecked") public <T> T mapper(Class<T> type) {
            T real = delegate.mapper(type);
            if (!MusePurposeMapper.class.equals(type)) return real;
            return (T) Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[]{type}, (proxy, method, args) -> {
                if ("insertTerm".equals(method.getName()) && ++termWrites >= 2) {
                    throw new IllegalStateException("simulated term write failure");
                }
                return method.invoke(real, args);
            });
        }

        @Override public <T> T inTransaction(java.util.function.Supplier<T> work) { return delegate.inTransaction(work); }

        @Override public void close() { }
    }
}