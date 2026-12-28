import { type UserAccess } from '@/wayfinder/pages';

/** The roles and direct permissions of an account as a form's boxes send them, in one order to compare. */
export type ShownAccess = { roles: string[]; permissions: string[] };

export function shownAccess(access: UserAccess): ShownAccess {
    return { roles: access.assigned.map(String).sort(), permissions: [...access.direct].sort() };
}

/** What the boxes hold now: with none ticked, a form has no field for them at all. */
export function enteredAccess(data: Record<string, unknown>): ShownAccess {
    const list = (value: unknown) => (Array.isArray(value) ? value.map(String).sort() : []);

    return { roles: list(data.roles), permissions: list(data.permissions) };
}

/** The access for the boxes to start with. */
export function withShown(access: UserAccess, { roles, permissions }: ShownAccess): UserAccess {
    return { ...access, assigned: roles.map(Number), direct: permissions };
}

/**
 * The lists the user changed, each with what was shown, against which the server applies what was added and taken away:
 * what someone else changed meanwhile stays.
 */
export function changedAccess(now: ShownAccess, shown: ShownAccess) {
    return {
        ...(!same(now.roles, shown.roles) && { roles: now.roles, roles_seen: shown.roles }),
        ...(!same(now.permissions, shown.permissions) && {
            permissions: now.permissions,
            permissions_seen: shown.permissions,
        }),
    };
}

/** What someone ticked or unticked, moved onto what the account holds now: as the server saves it. */
export function movedAccess(entered: ShownAccess, seen: ShownAccess, now: ShownAccess): ShownAccess {
    return {
        roles: moved(entered.roles, seen.roles, now.roles),
        permissions: moved(entered.permissions, seen.permissions, now.permissions),
    };
}

function moved(entered: string[], seen: string[], now: string[]) {
    const added = entered.filter((item) => !seen.includes(item));
    const kept = now.filter((item) => entered.includes(item) || !seen.includes(item));

    return [...new Set([...kept, ...added])].sort();
}

const same = (a: string[], b: string[]) => JSON.stringify(a) === JSON.stringify(b);
