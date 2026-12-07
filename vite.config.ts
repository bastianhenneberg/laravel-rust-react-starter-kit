import inertia from '@inertiajs/vite';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { defineConfig, lazyPlugins } from 'vite-plus';

export default defineConfig({
    lint: {
        ignorePatterns: ['public/**', 'bootstrap/ssr/**', 'storage/**', 'target/**'],
        // No leftovers: debug output, TODO notes and silenced checks without a reason.
        rules: {
            'no-console': 'error',
            'no-warning-comments': 'error',
            'typescript/ban-ts-comment': 'error',
            'unicorn/no-abusive-eslint-disable': 'error',
        },
        options: { denyWarnings: true, typeAware: true, typeCheck: true },
    },
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        // Written by the skills CLI, which would undo any reformatting; the route functions are written by
        // `wayfinder:generate`, whose `--check` in CI compares them byte for byte.
        ignorePatterns: [
            '**/*.md',
            'resources/views/**',
            'skills-lock.json',
            'resources/js/actions/**',
            'resources/js/wayfinder/**',
        ],
    },
    plugins: lazyPlugins(() => [
        // Serves and builds the app's assets for the Rust server; the tests import their modules directly and
        // need none of it. Under Vitest it would count as a dev server, which it refuses to be in CI.
        ...(process.env.VITEST
            ? []
            : [
                  laravel({
                      input: 'resources/js/app.tsx',
                      refresh: ['resources/views/**'],
                      // The Rust server uses HTTP by default.
                      detectTls: false,
                  }),
              ]),
        inertia(),
        react(),
        tailwindcss(),
    ]),
    test: {
        environment: 'happy-dom',
        // Outside pages/, whose every file Inertia bundles as a page...
        include: ['resources/js/tests/**/*.test.{ts,tsx}'],
        setupFiles: ['resources/js/tests/setup.ts'],
        // What the Laravel plugin, left out under Vitest, sets for the app.
        alias: { '@': '/resources/js' },
    },
    server: {
        host: 'localhost',
        // The app writes to storage/ and Cargo to target/: neither is a change to the frontend.
        watch: { ignored: ['**/storage/**', '**/target/**'] },
    },
});
