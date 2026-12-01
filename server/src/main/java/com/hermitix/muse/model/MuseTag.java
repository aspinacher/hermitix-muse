package com.hermitix.muse.model;

import java.time.LocalDateTime;

/**
 * 结构化标签（V11）：跨所有者的结构定义（与分类同级），名称全局唯一。
 * status = ACTIVE / MERGED / DISABLED；MERGED 时 mergedInto 指向存活标签，读时归一。
 */
public class MuseTag {
    private String id;
    private String name;
    private String status;
    private String mergedInto;
    /** 维度归属（V13）：档案维度名或交叉维度名（如「主题」）；'' 表示未归维；字典经 bootstrap 下发。 */
    private String dimension;
    private LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String value) { id = value; }
    public String getName() { return name; }
    public void setName(String value) { name = value; }
    public String getStatus() { return status; }
    public void setStatus(String value) { status = value; }
    public String getMergedInto() { return mergedInto; }
    public void setMergedInto(String value) { mergedInto = value; }
    public String getDimension() { return dimension; }
    public void setDimension(String value) { dimension = value; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime value) { createdAt = value; }
}
