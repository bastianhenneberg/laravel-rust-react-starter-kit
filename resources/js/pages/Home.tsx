import { PageHeader } from '@/components/page-header';
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia } from '@/components/ui/empty';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { LayoutGrid } from 'lucide-react';

export default function Home() {
    const { t } = useTranslation();

    return (
        <>
            <PageHeader title={t('app.home.title')} />
            <Empty className="border">
                <EmptyHeader>
                    <EmptyMedia variant="icon">
                        <LayoutGrid />
                    </EmptyMedia>
                    <EmptyDescription>{t('app.home.empty')}</EmptyDescription>
                </EmptyHeader>
            </Empty>
        </>
    );
}

Home.layout = breadcrumb('app.home.title');
