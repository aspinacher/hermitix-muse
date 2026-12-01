package com.hermitix.muse.model;

import java.time.LocalDateTime;

/**
 * 组合模板（V13）：一次抽卡的「配方」，由槽位序列定义（muse_combo_slot）。
 * owner 隔离（空串 = 全局共享，沿用 builtin 语义）；同 owner 组合名唯一。
 * status = ENABLED / DISABLED；DISABLED 组合不可抽卡（P2 引擎落地）。
 */
public class MuseCombo {
    private String id;
    private String ownerUserId;
    private String name;
    private String description;
    private String status;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String value) { id = value; }
    public String getOwnerUserId() { return ownerUserId; }
    public void setOwnerUserId(String value) { ownerUserId = value; }
    public String getName() { return name; }
    public void setName(String value) { name = value; }
    public String getDescription() { return description; }
    public void setDescription(String value) { description = value; }
    public String getStatus() { return status; }
    public void setStatus(String value) { status = value; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime value) { createdAt = value; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime value) { updatedAt = value; }
}
