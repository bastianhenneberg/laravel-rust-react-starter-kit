import { pageModules } from '@/wayfinder/page-modules';
import { describe, expect, it } from 'vite-plus/test';

// Only the keys: the loaders are never called, so no page is imported.
const pageFiles = Object.keys(import.meta.glob('../pages/**/*.tsx'))
    .map((path) => path.replace(/^\.\.\/pages\//, '').replace(/\.tsx$/, ''))
    .sort();

describe('the pages of the default build', () => {
    // A package on another minor of laravel-rust-wayfinder registers its pages there, and they would be missing from
    // the map, so the browser couldn't open them.
    it('resolves every page there is, from the application and the packages', () => {
        expect(Object.keys(pageModules).sort()).toEqual(pageFiles);
    });
});
