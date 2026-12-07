import { Avatar, AvatarFallback, AvatarImage } from '@/components/ui/avatar';
import { cn } from 'cn';

// The picture stands next to the name everywhere, so it needs no text of its own...
export function UserAvatar({ name, src, large = false }: { name: string; src: string | null; large?: boolean }) {
    return (
        <Avatar className={cn(large && 'size-20')}>
            {src && <AvatarImage src={src} alt="" />}
            <AvatarFallback className={cn('text-foreground', large && 'text-2xl')}>{initials(name)}</AvatarFallback>
        </Avatar>
    );
}

// Each word gives its first letter or digit: "Ada (Test)" is "AT", not "A(", and a word of signs gives none...
function initials(name: string): string {
    const firsts = name
        .split(/\s+/)
        .map((word) => word.match(/[\p{L}\p{N}]/u)?.[0])
        .filter((first) => first !== undefined);

    if (firsts.length === 0) {
        return '';
    }

    return (firsts[0] + (firsts.length > 1 ? firsts[firsts.length - 1] : '')).toUpperCase();
}
