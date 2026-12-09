/**
 * The frontend half of plural messages: picks the text for a number from a message the server
 * exported, by the browser's `Intl.PluralRules`, which names the same CLDR forms as the server.
 */

/**
 * A translation as the server exports it: a text, or one text for each plural form and exact number. A plural
 * message the page's language lacks comes from a fallback and names its own language under `@locale`.
 */
export type Message = string | Readonly<Record<string, string>>;

/** The text of `message` for `count` in `locale`: an exact form such as `=0` first, then the plural form. */
export function choose(message: Message, count: number, locale: string): string {
    if (typeof message === 'string') {
        return message;
    }

    const exact = message[`=${count}`];
    if (exact !== undefined) {
        return exact;
    }

    // Intl rounds to three decimals by default; the server reads every digit Rust writes. 20 is the most
    // browsers before Intl.NumberFormat v3 (Firefox 114, in Vite's default target) accept; more throws.
    const rules = new Intl.PluralRules(message['@locale'] ?? locale, { maximumFractionDigits: 20 });
    const form = rules.select(count);

    return message[form] ?? message.other ?? '';
}

/**
 * `count` as the language of `message` writes numbers, for its `:count`: `1,234.5` in English and `1.234,5` in German,
 * as the server writes it, from the same CLDR data.
 */
export function written(count: number, message: Message, locale: string): string {
    const language = typeof message === 'string' ? locale : (message['@locale'] ?? locale);

    return new Intl.NumberFormat(language, { maximumFractionDigits: 20 }).format(count);
}
