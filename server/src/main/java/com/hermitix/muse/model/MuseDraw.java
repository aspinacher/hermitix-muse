package com.hermitix.muse.model;

import java.time.LocalDateTime;

public final class MuseDraw {
    private String id;
    private String userId;
    private String categoriesJson;
    private String groupsJson;
    private String format;
    private String content;
    private long seed;
    private boolean favorite;
    private String note;
    private String algorithm = "java-random-v1";
    private String catalogFingerprint = "";
    private String purposeId;
    private String purposeSnapshotJson;
    private String prefSnapshotJson;
    /** 组合通道（V13/P2）：组合 ID 与快照（NULL=legacy 通道）；V13 预加列，P2 起写入。 */
    private String comboId;
    private String comboSnapshotJson;
    private LocalDateTime createdAt;
    public String getId() { return id; }
    public void setId(String value) { id = value; }
    public String getUserId() { return userId; }
    public void setUserId(String value) { userId = value; }
    public String getCategoriesJson() { return categoriesJson; }
    public void setCategoriesJson(String value) { categoriesJson = value; }
    public String getGroupsJson() { return groupsJson; }
    public void setGroupsJson(String value) { groupsJson = value; }
    public String getFormat() { return format; }
    public void setFormat(String value) { format = value; }
    public String getContent() { return content; }
    public void setContent(String value) { content = value; }
    public long getSeed() { return seed; }
    public void setSeed(long value) { seed = value; }
    public boolean isFavorite() { return favorite; }
    public void setFavorite(boolean value) { favorite = value; }
    public String getNote() { return note; }
    public void setNote(String value) { note = value; }
    public String getAlgorithm() { return algorithm; }
    public void setAlgorithm(String value) { algorithm = value; }
    public String getCatalogFingerprint() { return catalogFingerprint; }
    public void setCatalogFingerprint(String value) { catalogFingerprint = value; }
    public String getPurposeId() { return purposeId; }
    public void setPurposeId(String value) { purposeId = value; }
    public String getPurposeSnapshotJson() { return purposeSnapshotJson; }
    public void setPurposeSnapshotJson(String value) { purposeSnapshotJson = value; }
    public String getPrefSnapshotJson() { return prefSnapshotJson; }
    public void setPrefSnapshotJson(String value) { prefSnapshotJson = value; }
    public String getComboId() { return comboId; }
    public void setComboId(String value) { comboId = value; }
    public String getComboSnapshotJson() { return comboSnapshotJson; }
    public void setComboSnapshotJson(String value) { comboSnapshotJson = value; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime value) { createdAt = value; }
}
