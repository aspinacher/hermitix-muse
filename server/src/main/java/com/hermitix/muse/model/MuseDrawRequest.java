package com.hermitix.muse.model;

import java.util.List;

/**
 * 抽卡请求：purposeId 走「目的词条组合」通道，与 categories 直传通道互斥。
 * tags 为标签筛选（V11）：与 categories 同时给出时取交集（先按分类、再按标签过滤），空/缺省 = 不筛选；与 purposeId 互斥。
 * preferenceIds 为偏好收窄：null = 适用该目的（或全局 *）的全部启用偏好；空列表 = 显式不带任何偏好。
 * comboId 为组合通道（V13/P2）：与 categories/purposeId/tags 互斥，也与 preferenceIds 互斥
 * （偏好语义锚定目的，组合通道复合裁决属协调规则引擎范畴，本期不做）。
 */
public record MuseDrawRequest(List<String> categories, List<String> tags, int count, String format, boolean online,
                              String query, Long seed, String purposeId, List<String> preferenceIds, String comboId) { }
