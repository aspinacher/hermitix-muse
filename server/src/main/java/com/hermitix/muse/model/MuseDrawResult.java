package com.hermitix.muse.model;

import java.time.LocalDateTime;
import java.util.List;

public record MuseDrawResult(String id, List<MuseDrawGroup> groups, String format, String content,
                             List<String> warnings, LocalDateTime createdAt, long seed,
                             boolean favorite, String note, String algorithm, String catalogFingerprint,
                             String purposeId, Object purposeSnapshot, Object prefSnapshot,
                             List<java.util.Map<String, Object>> appliedPreferences,
                             /** 抽卡理由（可解释性）：分类 id → 偏好 id → 该偏好命中的词条 id 列表。
                              *  与 appliedPreferences 平行且**不参与指纹计算**（指纹口径由 appliedPreferences 决定，
                              *  保持 oracle 向量不变）；appliedPreferences 给「哪条偏好生效」，drawReasons 给「命中了哪些词条」。 */
                             java.util.Map<String, java.util.Map<String, List<String>>> drawReasons) { }
