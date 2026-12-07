import { FieldDescription, FieldGroup } from '@/components/ui/field';
import { cn } from 'cn';
import { type ReactNode, useId } from 'react';

export function FormSection({
    id: anchor,
    title,
    description,
    children,
}: {
    id?: string;
    title: string;
    description?: string;
    children: ReactNode;
}) {
    const id = useId();

    return (
        <section
            id={anchor}
            aria-labelledby={id}
            className="grid gap-x-10 gap-y-4 border-t pt-8 md:grid-cols-[minmax(0,1fr)_minmax(0,2fr)]"
        >
            <div className="grid content-start gap-1">
                <h2 id={id} className="text-base font-medium">
                    {title}
                </h2>
                {description && <FieldDescription>{description}</FieldDescription>}
            </div>
            <FieldGroup>{children}</FieldGroup>
        </section>
    );
}

// The buttons of a section, at its end...
export function FormActions({ children, className }: { children: ReactNode; className?: string }) {
    return <div className={cn('flex flex-wrap items-center justify-end gap-3', className)}>{children}</div>;
}

// ...and those of the whole page, below its last section.
export function FormFooter({ children }: { children: ReactNode }) {
    return <FormActions className="border-t pt-6">{children}</FormActions>;
}
