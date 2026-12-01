package com.hermitix.muse.model;

import java.time.LocalDateTime;

/** 抽卡偏好：用户自有的一条池修饰规则（白名单/排除/权重），purpose_id='*' 表示跨目的全局偏好。 */
public final class MusePreference {
    private String id;
    private String ownerUserId;
    private String purposeId;
    private String name;
    private String scope;
    private String category;
    private String mode;
    private String selectorJson;
    private String paramsJson;
    private boolean enabled = true;
    private int priority;
    private String note;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String value) { id = value; }
    public String getOwnerUserId() { return ownerUserId; }
    public void setOwnerUserId(String value) { ownerUserId = value; }
    public String getPurposeId() { return purposeId; }
    public void setPurposeId(String value) { purposeId = value; }
    public String getName() { return name; }
    public void setName(String value) { name = value; }
    public String getScope() { return scope; }
    public void setScope(String value) { scope = value; }
    public String getCategory() { return category; }
    public void setCategory(String value) { category = value; }
    public String getMode() { return mode; }
    public void setMode(String value) { mode = value; }
    public String getSelectorJson() { return selectorJson; }
    public void setSelectorJson(String value) { selectorJson = value; }
    public String getParamsJson() { return paramsJson; }
    public void setParamsJson(String value) { paramsJson = value; }
    public boolean isEnabled() { return enabled; }
    public void setEnabled(boolean value) { enabled = value; }
    public int getPriority() { return priority; }
    public void setPriority(int value) { priority = value; }
    public String getNote() { return note; }
    public void setNote(String value) { note = value; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime value) { createdAt = value; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime value) { updatedAt = value; }
}
