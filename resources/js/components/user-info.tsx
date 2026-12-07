import { UserAvatar } from '@/components/user-avatar';
import { type SignedIn } from '@/wayfinder/pages';

export function UserInfo({ user, showEmail = false }: { user: SignedIn; showEmail?: boolean }) {
    return (
        <>
            <UserAvatar name={user.name} src={user.avatar} />
            <div className="grid flex-1 text-left text-sm leading-tight">
                <span className="truncate font-medium">{user.name}</span>
                {showEmail && <span className="truncate text-xs text-muted-foreground">{user.email}</span>}
            </div>
        </>
    );
}
