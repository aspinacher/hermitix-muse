package com.hermitix.muse.model;

import java.util.List;

/**
 * 词条管理分页结果（V12）。total = 当前筛选条件下的全量命中数（与 items 的页无关）；
 * page/size 为生效分页参数回声，调用方据此渲染页码与切换页大小。
 */
public final class MuseMaterialPage {
    private final List<MuseMaterial> items;
    private final long total;
    private final int page;
    private final int size;

    public MuseMaterialPage(List<MuseMaterial> items, long total, int page, int size) {
        this.items = items;
        this.total = total;
        this.page = page;
        this.size = size;
    }

    public List<MuseMaterial> getItems() { return items; }
    public long getTotal() { return total; }
    public int getPage() { return page; }
    public int getSize() { return size; }
}