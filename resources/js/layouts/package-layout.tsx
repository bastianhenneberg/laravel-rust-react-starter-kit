import PackageUi from '@/components/package-ui';
import { type ReactNode } from 'react';

// Only the packages' pages need the application's table, so `layoutsOf` loads it with them, before the page draws: it
// stays out of every other page, and a page never waits for it with nothing on the screen.
export default function PackageLayout({ children }: { children: ReactNode }) {
    return <PackageUi>{children}</PackageUi>;
}
