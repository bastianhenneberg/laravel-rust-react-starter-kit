import { type RefObject, useEffect, useState } from 'react';

type Values = Record<string, unknown>;

/** How a field the user changed takes a new value of the record: what they entered, moved onto what it is now. */
type Rebase<T extends Values> = { [K in keyof T]?: (entered: T[K], seen: T[K], now: T[K]) => T[K] };

/**
 * The record a form's fields are compared with to tell what its user changed, renewed when the page brings the record
 * anew, such as after a refused save. A field its user left as shown takes the new value. One they changed keeps their
 * input; with a `rebase`, their change moves onto the new value instead, so the form shows what saving will make of it.
 * `shown` is the newest record in either case: input that differs from it is a change, even one put back to what the
 * form showed first. `values` is what the fields start with, and `key(field)` changes with each value a field takes,
 * so the form mounts that field anew to show it.
 */
export function useShownValues<T extends Values>(
    current: T,
    form: RefObject<{ getData: () => Values } | null>,
    entered: (data: Values) => T,
    rebase: Rebase<T> = {},
) {
    const [shown, setShown] = useState(current);
    const [values, setValues] = useState(current);
    const [renewals, setRenewals] = useState<Partial<Record<keyof T, number>>>({});
    const [changedMeanwhile, setChangedMeanwhile] = useState(false);
    const latest = JSON.stringify(current);

    useEffect(() => {
        const now = JSON.parse(latest) as T;
        const changed: (keyof T)[] = Object.keys(now).filter((field) => !same(now[field], shown[field]));
        const data = form.current?.getData();
        if (changed.length === 0 || data === undefined) return;

        const typed = entered(data);
        const renewed = changed.flatMap((field) => {
            const move = rebase[field];
            if (same(typed[field], shown[field])) return [[field, now[field]] as const];
            return move ? [[field, move(typed[field], shown[field], now[field])] as const] : [];
        });
        setChangedMeanwhile(true);
        setShown(now);
        if (renewed.length === 0) return;

        setValues((values) => ({ ...values, ...Object.fromEntries(renewed) }));
        setRenewals((renewals) => ({
            ...renewals,
            ...Object.fromEntries(renewed.map(([field]) => [field, (renewals[field] ?? 0) + 1])),
        }));
    }, [latest, shown, form, entered, rebase]);

    return { shown, values, changedMeanwhile, key: (field: keyof T) => `${String(field)}-${renewals[field] ?? 0}` };
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
