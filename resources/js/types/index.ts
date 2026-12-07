import { type TranslationKey, type Translations } from '@/lib/i18n';
import { type SharedData as Shared } from '@/wayfinder/pages';

// A locale is any folder under `lang/`.
export type Locale = string;

// What every change answers with, see `src/http/toast.rs`.
interface Toast {
    type: 'success' | 'info' | 'warning' | 'error';
    message: TranslationKey;
    replace?: Record<string, string | number>;
}

// The app's shared props, generated from `handle_inertia_requests.rs`, and those of laravel-rust-localization.
export type SharedData = Shared & {
    locale: Locale;
    locales: Locale[];
    localeSwitcher: boolean;
    fallbackLocale: Locale;
    dir: 'ltr' | 'rtl';
    translations: Translations;
};

// Finished text, like the menus; only the crumbs before the current page are links...
export interface BreadcrumbItem {
    title: string;
    href?: string;
}

declare module '@inertiajs/core' {
    export interface InertiaConfig {
        sharedPageProps: SharedData;
        flashDataType: {
            toast?: Toast;
            mail_error?: string;
            mcp_token?: { name: string; command: string; plain: string };
            client_secret?: { name: string; client_id: string; secret: string; token_url: string };
        };
        layoutProps: { breadcrumbs: BreadcrumbItem[] };
    }
}
