import { pageModules } from '@/wayfinder/page-modules';
import { describe, expect, it } from 'vite-plus/test';

// Only the keys: the loaders are never called, so no page is imported.
// The console's pages come only with the build with tenants, whose page modules CI's job Rust (tenants) generates and
// checks with `WITH_TENANTS=1`.
const pageFiles = Object.keys(import.meta.glob('../pages/**/*.tsx'))
    .map((path) => path.replace(/^\.\.\/pages\//, '').replace(/\.tsx$/, ''))
    .filter((page) => process.env.WITH_TENANTS || !page.startsWith('vendor/multi-tenant/'))
    .sort();

describe('the pages of this build', () => {
    // A package on another minor of laravel-rust-wayfinder registers its pages there, and they would be missing from
    // the map, so the browser couldn't open them.
    it('resolves every page there is, from the application and the packages', () => {
        expect(Object.keys(pageModules).sort()).toEqual(pageFiles);
    });
});
