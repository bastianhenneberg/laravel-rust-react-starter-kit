// A menu entry stays current on the pages below it, but `/users` isn't current on `/users-archive`...
export function isCurrent(url: string, href: string) {
    const path = url.split('?')[0];

    return path === href || path.startsWith(`${href}/`);
}
