import { lazy, type ReactNode, Suspense } from 'react';

// Only the packages' pages need the application's table, so it loads with them and stays out of every other page...
const PackageUi = lazy(() => import('@/components/package-ui'));

export default function PackageLayout({ children }: { children: ReactNode }) {
    return (
        <Suspense>
            <PackageUi>{children}</PackageUi>
        </Suspense>
    );
}
