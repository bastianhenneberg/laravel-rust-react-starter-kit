import { frameOf } from '@/layouts/frame';
import { globSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vite-plus/test';

// The package draws the frame of a page for guests itself; the app's sidebar around it would offer a signed-out
// visitor an empty navigation...
const guestPages = globSync('resources/js/pages/vendor/authentication/*.tsx')
    .filter((path) => readFileSync(path, 'utf8').includes('<GuestFrame'))
    .map((path) => path.replace(/^resources\/js\/pages\//, '').replace(/\.tsx$/, ''));

describe('frameOf', () => {
    it('finds the package pages for guests', () => {
        expect(guestPages).toContain('vendor/authentication/MagicLink');
    });

    it.each(guestPages)('leaves the app frame off %s', (page) => {
        expect(frameOf(page)).toBe('guest');
    });

    it('frames the package pages for signed-in people and the app pages with the app', () => {
        expect(frameOf('vendor/authentication/Security')).toBe('package');
        expect(frameOf('users/Index')).toBe('app');
        expect(frameOf('Error')).toBe('bare');
    });
});
