package com.hermitix.muse.model;

import java.util.List;

/**
 * 抽卡请求：purposeId 走「目的词条组合」通道，与 categories 直传通道互斥。
 * preferenceIds 为偏好收窄：null = 适用该目的（或全局 *）的全部启用偏好；空列表 = 显式不带任何偏好。
 */
public record MuseDrawRequest(List<String> categories, int count, String format, boolean online, String query,
                              Long seed, String purposeId, List<String> preferenceIds) { }
