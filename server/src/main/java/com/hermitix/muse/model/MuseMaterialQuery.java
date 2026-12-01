package com.hermitix.muse.model;

/**
 * 词条管理分页查询（V12）。category/status 为空串 = 不筛；sort 白名单由服务端校验
 * （recent=创建时间倒序 / name=名称升序）；size <= 0 时取设置 materials.page.size.default。
 */
public record MuseMaterialQuery(String category, String keyword, String status, String sort, int page, int size) {
    public MuseMaterialQuery(String category, String keyword) {
        this(category, keyword, null, "recent", 1, 0);
    }
}