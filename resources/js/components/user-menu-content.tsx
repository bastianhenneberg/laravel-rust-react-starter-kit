import { DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator } from '@/components/ui/dropdown-menu';
import { UserInfo } from '@/components/user-info';
import { useTranslation } from '@/lib/i18n';
import { type SignedIn } from '@/wayfinder/pages';
import { Link, router, usePage } from '@inertiajs/react';
import { LogOut, UserRound } from 'lucide-react';

export function UserMenuContent({ user }: { user: SignedIn }) {
    const { t } = useTranslation();
    const { links } = usePage().props;

    return (
        <>
            <DropdownMenuLabel className="p-0 font-normal">
                <div className="flex items-center gap-2 px-1 py-1.5 text-left text-sm">
                    <UserInfo user={user} showEmail />
                </div>
            </DropdownMenuLabel>
            <DropdownMenuSeparator />
            <DropdownMenuItem asChild>
                <Link className="block w-full" href={links.profile} prefetch>
                    <UserRound className="mr-2 size-4" />
                    {t('app.user.profile')}
                </Link>
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem asChild>
                {/* Prefetched pages belong to the signed-out user, so they must not survive the logout... */}
                <Link
                    className="block w-full"
                    method="post"
                    href={links.logout}
                    as="button"
                    onClick={() => router.flushAll()}
                >
                    <LogOut className="mr-2 size-4" />
                    {t('app.user.logout')}
                </Link>
            </DropdownMenuItem>
        </>
    );
}
