import { AppLogo } from '@/components/app-logo';
import { NavAdministration } from '@/components/nav-administration';
import { NavMain } from '@/components/nav-main';
import { NavUser } from '@/components/nav-user';
import {
    Sidebar,
    SidebarContent,
    SidebarFooter,
    SidebarHeader,
    SidebarMenu,
    SidebarMenuButton,
    SidebarMenuItem,
    useSidebar,
} from '@/components/ui/sidebar';
import { useTranslation } from '@/lib/i18n';
import { Link, router, usePage } from '@inertiajs/react';
import { useEffect } from 'react';

/**
 * Closes the menu on a phone, where it lies over the page, as soon as a page is opened, from a link or with the
 * browser's back and forward. What loads in the background, such as a prefetched link or a reload, leaves it open. So
 * does signing out, which leaves the page and its menu anyway.
 */
function useCloseOnVisit() {
    const { setOpenMobile } = useSidebar();

    useEffect(() => {
        const stopWatchingVisits = router.on('before', ({ detail: { visit } }) => {
            if (visit.method === 'get' && !visit.async) {
                setOpenMobile(false);
            }
        });
        // Back and forward show a page Inertia kept, without a visit.
        const stopWatchingHistory = router.on('navigate', ({ detail: { type } }) => {
            if (type === 'history') {
                setOpenMobile(false);
            }
        });

        return () => {
            stopWatchingVisits();
            stopWatchingHistory();
        };
    }, [setOpenMobile]);
}

export function AppSidebar() {
    useCloseOnVisit();
    const { navigation, module_links, administration, links } = usePage().props;
    const { t } = useTranslation();
    const current = module_links.find((module) => module.active);

    return (
        <Sidebar collapsible="icon" variant="inset">
            <SidebarHeader>
                <SidebarMenu>
                    <SidebarMenuItem>
                        <SidebarMenuButton size="lg" asChild>
                            <Link href={current?.href ?? links.home} prefetch>
                                <AppLogo title={current?.title} />
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                </SidebarMenu>
            </SidebarHeader>

            <SidebarContent>
                <NavMain items={navigation} label={administration?.active ? t('Administration') : undefined} />
            </SidebarContent>

            <SidebarFooter>
                <NavAdministration />
                <NavUser />
            </SidebarFooter>
        </Sidebar>
    );
}
