import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { type FormEvent, type ReactNode } from 'react';

// Asks before a change, as a form of its own so Enter confirms. The dialog renders in a portal, yet React
// bubbles its submit along the component tree to any form the dialog sits in, so it stops there...
export function ConfirmDialog({
    open,
    title,
    description,
    cancel,
    confirm,
    destructive = false,
    canConfirm = true,
    processing,
    onCancel,
    onConfirm,
    children,
}: {
    open: boolean;
    title: string;
    description: string | string[];
    cancel: string;
    confirm: string;
    destructive?: boolean;
    /** Whether the dialog holds what it needs, such as a name it asks for. */
    canConfirm?: boolean;
    processing: boolean;
    onCancel: () => void;
    onConfirm: () => void;
    children?: ReactNode;
}) {
    function submit(event: FormEvent) {
        event.preventDefault();
        event.stopPropagation();
        onConfirm();
    }

    return (
        <Dialog open={open} onOpenChange={(isOpen) => !isOpen && !processing && onCancel()}>
            <DialogContent>
                <form onSubmit={submit} className="grid gap-6">
                    <DialogHeader>
                        <DialogTitle>{title}</DialogTitle>
                        {[description].flat().map((text) => (
                            <DialogDescription key={text}>{text}</DialogDescription>
                        ))}
                    </DialogHeader>
                    {children}
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={onCancel}>
                            {cancel}
                        </Button>
                        <Button
                            type="submit"
                            variant={destructive ? 'destructive' : 'default'}
                            disabled={processing || !canConfirm}
                        >
                            {confirm}
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
