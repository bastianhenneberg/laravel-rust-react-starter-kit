import { frameOf, layoutsOf } from '@/layouts/frame';
import { render, screen } from '@testing-library/react';
import { globSync, readFileSync } from 'node:fs';
import { createElement } from 'react';
import { describe, expect, it } from 'vite-plus/test';

// The package draws the frame of a page for guests itself; the app's sidebar around it would offer a signed-out
// visitor an empty navigation.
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

describe('layoutsOf', () => {
    // React reveals a page that waited for a lazily loaded part no sooner than 300 ms after it showed nothing in its
    // place: signing out from a page without the packages' table left the screen empty that long.
    it('draws a sign-in page at once inside its frame', async () => {
        const [, PackageLayout] = await layoutsOf('vendor/authentication/Login');

        render(createElement(PackageLayout, null, createElement('p', null, 'Sign in')));

        expect(screen.queryByText('Sign in')).not.toBeNull();
    });

    // A static import anywhere on the way in would put the packages' table back into every page's download.
    it.each(['resources/js/app.tsx', 'resources/js/layouts/frame.ts'])(
        "%s imports the packages' table only on demand",
        (path) => {
            expect(readFileSync(path, 'utf8')).not.toMatch(/^import [^;]*['"]@\/layouts\/package-layout['"]/m);
        },
    );
});
