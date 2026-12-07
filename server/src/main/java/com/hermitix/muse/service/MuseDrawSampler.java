package com.hermitix.muse.service;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;
import java.util.random.RandomGenerator;

import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.nio.charset.StandardCharsets;
import java.util.HexFormat;

/**
 * 抽卡采样协作者：均匀路径（降序 Fisher-Yates 取前 count）与加权路径（指数键无放回）
 * 共用同一实现（CLI S3/S4 oracle 夹具在线 draw 复用），外加加权指纹（含生效偏好摘要）。
 * 2026-12-07 自 MuseService 拆出（规则 22）。全部静态——无状态，包级可见供 oracle 夹具直调。
 */
final class MuseDrawSampler {
    private static final ObjectMapper APPLIED_JSON = new ObjectMapper();

    private MuseDrawSampler() { }

    private static void shuffle(List<MuseMaterial> items, RandomGenerator random) {
        for (int index = items.size() - 1; index > 0; index--) {
            int other = random.nextInt(index + 1);
            MuseMaterial swap = items.get(index);
            items.set(index, items.get(other));
            items.set(other, swap);
        }
    }

    static List<MuseMaterial> uniformTake(MuseCategory category, List<MuseMaterial> sortedPool,
            RandomGenerator random, int count) {
        if (sortedPool.size() < count) {
            throw new IllegalArgumentException("分类「" + category.label() + "」当前只有 "
                    + sortedPool.size() + " 个候选词条，无法无重复抽取 " + count + " 轮；请减少数量或更换词条组合");
        }
        List<MuseMaterial> shuffled = new ArrayList<>(sortedPool);
        shuffle(shuffled, random);
        return new ArrayList<>(shuffled.subList(0, count));
    }

    static List<MuseMaterial> weightedSample(List<MuseMaterial> pool, double[] weights, int count,
            RandomGenerator random) {
        record Keyed(int index, double key, String id) { }
        List<Keyed> keyed = new ArrayList<>(pool.size());
        for (int index = 0; index < pool.size(); index++) {
            double u = random.nextDouble();
            if (u <= 0.0d) u = Double.MIN_VALUE; // nextDouble ∈ [0,1)；防御性避免 -ln(0)
            keyed.add(new Keyed(index, -Math.log(u) / weights[index], pool.get(index).getId()));
        }
        keyed.sort(Comparator.comparingDouble(Keyed::key).thenComparing(Keyed::id));
        List<MuseMaterial> result = new ArrayList<>(count);
        for (int index = 0; index < count; index++) result.add(pool.get(keyed.get(index).index()));
        return result;
    }

    static String preferenceAwareFingerprint(List<MuseCategory> categories,
            Map<String, List<MuseMaterial>> pools, List<Map<String, Object>> applied) {
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            digest.update(MuseService.catalogFingerprint(categories, pools).getBytes(StandardCharsets.UTF_8));
            digest.update((byte) 31);
            digest.update(APPLIED_JSON.writeValueAsString(applied).getBytes(StandardCharsets.UTF_8));
            return HexFormat.of().formatHex(digest.digest());
        } catch (java.security.NoSuchAlgorithmException impossible) {
            throw new IllegalStateException(impossible);
        } catch (JsonProcessingException failure) {
            throw new IllegalStateException("偏好摘要序列化失败", failure);
        }
    }
}
