package com.hermitix.muse.model;

import java.time.LocalDateTime;
import java.util.List;

public record MuseDrawResult(String id, List<MuseDrawGroup> groups, String format, String content,
                             List<String> warnings, LocalDateTime createdAt, long seed,
                             boolean favorite, String note, String algorithm, String catalogFingerprint,
                             String purposeId, Object purposeSnapshot, Object prefSnapshot,
                             List<java.util.Map<String, Object>> appliedPreferences,
                             String comboId, Object comboSnapshot) { }
