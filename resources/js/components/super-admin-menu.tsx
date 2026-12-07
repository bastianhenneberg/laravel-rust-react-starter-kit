import { NavIcon } from '@/components/nav-icon';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { isCurrent } from '@/lib/navigation';
import { useTranslation } from '@/lib/i18n';
import { Link, usePage } from '@inertiajs/react';
import { ChevronDown, ShieldCheck } from 'lucide-react';

export function SuperAdminMenu() {
    const { super_admin_menu: menu } = usePage().props;
    const { url } = usePage();
    const { t } = useTranslation();

    if (!menu) {
        return null;
    }

    return (
        <DropdownMenu>
            <DropdownMenuTrigger asChild>
                <Button variant="outline" size="sm" aria-label={t('app.nav.super_admin')}>
                    <ShieldCheck />
                    <span className="hidden sm:inline">{t('app.nav.super_admin')}</span>
                    <ChevronDown className="hidden sm:block" />
                </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="min-w-48">
                <DropdownMenuLabel>{t('app.nav.super_admin')}</DropdownMenuLabel>
                <DropdownMenuSeparator />
                {menu.map((item) => (
                    <DropdownMenuItem key={item.href} asChild>
                        <Link
                            href={item.href}
                            prefetch
                            aria-current={isCurrent(url, item.href) ? 'page' : undefined}
                            className="aria-[current=page]:bg-accent"
                        >
                            <NavIcon name={item.icon} />
                            {item.title}
                        </Link>
                    </DropdownMenuItem>
                ))}
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
