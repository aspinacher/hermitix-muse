package com.hermitix.muse.model;

import com.fasterxml.jackson.annotation.JsonIgnoreProperties;
import java.util.List;

/** 批量导入请求体（V14）：items 必须非空且数量 ≤ muse_setting 的 material.import.batch.max。 */
@JsonIgnoreProperties(ignoreUnknown = true)
public record MuseMaterialImportPayload(List<MuseMaterialImportItem> items) { }
