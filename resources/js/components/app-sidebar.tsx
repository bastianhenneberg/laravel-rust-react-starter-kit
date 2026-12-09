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
} from '@/components/ui/sidebar';
import { useTranslation } from '@/lib/i18n';
import { Link, usePage } from '@inertiajs/react';

export function AppSidebar() {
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
                <NavMain items={navigation} label={administration?.active ? t('app.nav.administration') : undefined} />
            </SidebarContent>

            <SidebarFooter>
                <NavAdministration />
                <NavUser />
            </SidebarFooter>
        </Sidebar>
    );
}
