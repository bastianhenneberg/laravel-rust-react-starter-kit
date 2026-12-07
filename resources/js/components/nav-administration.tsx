import { NavIcon } from '@/components/nav-icon';
import { SidebarMenu, SidebarMenuButton, SidebarMenuItem } from '@/components/ui/sidebar';
import { Link, usePage } from '@inertiajs/react';

export function NavAdministration() {
    const { administration } = usePage().props;

    if (!administration) {
        return null;
    }

    return (
        <SidebarMenu>
            <SidebarMenuItem>
                <SidebarMenuButton asChild isActive={administration.active} tooltip={administration.title}>
                    <Link href={administration.href} prefetch>
                        <NavIcon name={administration.icon} />
                        <span>{administration.title}</span>
                    </Link>
                </SidebarMenuButton>
            </SidebarMenuItem>
        </SidebarMenu>
    );
}
