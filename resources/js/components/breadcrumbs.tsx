import {
    Breadcrumb,
    BreadcrumbItem,
    BreadcrumbLink,
    BreadcrumbList,
    BreadcrumbPage,
    BreadcrumbSeparator,
} from '@/components/ui/breadcrumb';
import { useTranslation } from '@/lib/i18n';
import { type BreadcrumbItem as BreadcrumbItemType } from '@/types';
import { Link } from '@inertiajs/react';
import { Fragment } from 'react';

// The header band cannot grow, so on phones only the current page is shown instead of wrapping...
export function Breadcrumbs({ breadcrumbs }: { breadcrumbs: BreadcrumbItemType[] }) {
    const { t } = useTranslation();

    if (breadcrumbs.length === 0) {
        return null;
    }

    return (
        <Breadcrumb aria-label={t('app.nav.breadcrumbs')} className="min-w-0">
            <BreadcrumbList className="flex-nowrap">
                {breadcrumbs.map((item, index) => {
                    const isCurrent = index === breadcrumbs.length - 1;

                    return (
                        <Fragment key={item.title}>
                            <BreadcrumbItem className={isCurrent ? 'min-w-0' : 'hidden md:inline-flex'}>
                                {isCurrent || !item.href ? (
                                    <BreadcrumbPage className="truncate">{item.title}</BreadcrumbPage>
                                ) : (
                                    <BreadcrumbLink asChild>
                                        <Link href={item.href}>{item.title}</Link>
                                    </BreadcrumbLink>
                                )}
                            </BreadcrumbItem>
                            {!isCurrent && <BreadcrumbSeparator className="hidden md:block" />}
                        </Fragment>
                    );
                })}
            </BreadcrumbList>
        </Breadcrumb>
    );
}
