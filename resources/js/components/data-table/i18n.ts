import { choose, type Message, written } from '@/lib/choose';
import { fill, isMessage, lookUp, type Translations } from '@/lib/i18n';
import { usePage } from '@inertiajs/react';

// The table's own wording, so it needs nothing from the application around it. An application overrides any of
// it under the same key in the translations it shares with every page...
const en = {
    'data_table.columns': 'Columns',
    'data_table.columns_label': 'Show or hide columns',
    'data_table.filters': 'Filters',
    'data_table.all': 'All',
    'data_table.search': 'Search',
    'data_table.reset': 'Reset filters',
    'data_table.loading': 'Loading…',
    'data_table.pages': 'Pages',
    'data_table.page': 'Page :current of :last',
    'data_table.total': { one: ':count entry', other: ':count entries' },
    'data_table.previous': 'Previous',
    'data_table.next': 'Next',
    'data_table.any_day': 'Any day',
    'data_table.clear_day': 'Clear',
} as const;

type Wording = typeof en;

export type DataTableMessage = { [Key in keyof Wording]: Wording[Key] extends string ? Key : never }[keyof Wording];

/** The table's plural messages, chosen by a number with `choice`. */
export type DataTablePlural = Exclude<keyof Wording, DataTableMessage>;

const messages: Record<string, { [Key in keyof Wording]: Wording[Key] extends string ? string : Message }> = {
    en,
    de: {
        'data_table.columns': 'Spalten',
        'data_table.columns_label': 'Spalten ein- oder ausblenden',
        'data_table.filters': 'Filter',
        'data_table.all': 'Alle',
        'data_table.search': 'Suchen',
        'data_table.reset': 'Filter zurücksetzen',
        'data_table.loading': 'Wird geladen …',
        'data_table.pages': 'Seiten',
        'data_table.page': 'Seite :current von :last',
        'data_table.total': { one: ':count Eintrag', other: ':count Einträge' },
        'data_table.previous': 'Zurück',
        'data_table.next': 'Weiter',
        'data_table.any_day': 'Beliebiger Tag',
        'data_table.clear_day': 'Leeren',
    },
};

/** The language the table speaks, as the app around it chose: `de`, `en` and so on. */
export function useDataTableLanguage() {
    return usePage<{ locale?: string }>().props.locale?.split('-')[0] ?? 'en';
}

export function useDataTableText() {
    const { translations, locale } = usePage<{ translations?: Translations; locale?: string }>().props;
    const language = useDataTableLanguage();
    const own = messages[language] ?? en;

    const text = (key: DataTableMessage, replace: Record<string, string | number> = {}) => {
        const found = lookUp(translations, key);

        return fill(typeof found === 'string' ? found : own[key], replace);
    };
    // A plural message the app shares overrides the table's own as a whole...
    const choice = (key: DataTablePlural, count: number, replace: Record<string, string | number> = {}) => {
        const found = lookUp(translations, key);
        const message = isMessage(found) ? found : own[key];

        const messageLocale = locale ?? language;

        return fill(choose(message, count, messageLocale), {
            count: written(count, message, messageLocale),
            ...replace,
        });
    };

    return Object.assign(text, { choice });
}

export { messages as dataTableMessages };
