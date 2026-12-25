import { store } from '@/actions/app/http/handlers/profile/avatar';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Slider } from '@/components/ui/slider';
import { useTranslation } from '@/lib/i18n';
import { router } from '@inertiajs/react';
import { ZoomIn, ZoomOut } from 'lucide-react';
import { useEffect, useState } from 'react';
import Cropper, { type Area } from 'react-easy-crop';
// The cropper's stylesheet comes with the page's own CSS: injected as a <style>, the policy would refuse it.
import 'react-easy-crop/react-easy-crop.css';

// Twice what the server keeps, so its downscaling still has pixels to choose from.
const SIZE = 512;

export default function AvatarCropDialog({ file, onClose }: { file: File; onClose: () => void }) {
    const { t } = useTranslation();
    const [source, setSource] = useState<string>();
    const [crop, setCrop] = useState({ x: 0, y: 0 });
    const [zoom, setZoom] = useState(1);
    const [area, setArea] = useState<Area>();
    const [processing, setProcessing] = useState(false);
    const [failure, setFailure] = useState<string>();
    const [ready, setReady] = useState(false);
    const [content, setContent] = useState<HTMLDivElement | null>(null);

    useEffect(() => {
        const url = URL.createObjectURL(file);
        setSource(url);
        setCrop({ x: 0, y: 0 });
        setZoom(1);
        setArea(undefined);
        setFailure(undefined);

        return () => URL.revokeObjectURL(url);
    }, [file]);

    // The cropper measures its frame once; while the dialog still zooms in, it would measure it too small.
    // The portal mounts the content a render after opening, so the wait starts once both are there.
    useEffect(() => {
        setReady(false);

        if (!content) {
            return;
        }

        let current = true;
        void Promise.allSettled(content.getAnimations().map((animation) => animation.finished)).then(
            () => current && setReady(true),
        );

        return () => {
            current = false;
        };
    }, [file, content]);

    async function apply() {
        if (!source || !area) {
            return;
        }

        setProcessing(true);
        setFailure(undefined);

        let picture: Blob;
        try {
            picture = await cropped(source, area);
        } catch {
            setProcessing(false);
            setFailure(t("The picture can't be read. Please choose another one."));
            return;
        }

        // A visit Inertia cancels ends without success or errors, and must not close the dialog silently.
        let answered = false;
        router.post(
            store(),
            { avatar: new File([picture], 'avatar.png', { type: 'image/png' }) },
            {
                forceFormData: true,
                preserveScroll: true,
                onSuccess: () => {
                    answered = true;
                    onClose();
                },
                onError: () => {
                    answered = true;
                    onClose();
                },
                onFinish: () => {
                    setProcessing(false);
                    if (!answered) {
                        setFailure(t("The picture couldn't be uploaded. Please try again."));
                    }
                },
            },
        );
    }

    return (
        <Dialog open onOpenChange={(open) => !open && !processing && onClose()}>
            <DialogContent ref={setContent}>
                <DialogHeader>
                    <DialogTitle>{t('Choose the crop')}</DialogTitle>
                    <DialogDescription>
                        {t('Drag and zoom the picture until the part you want fits the circle.')}
                    </DialogDescription>
                </DialogHeader>
                <div className="relative aspect-square w-full overflow-hidden rounded-md bg-muted">
                    {source && ready && (
                        <Cropper
                            image={source}
                            crop={crop}
                            zoom={zoom}
                            maxZoom={4}
                            aspect={1}
                            cropShape="round"
                            showGrid={false}
                            onCropChange={setCrop}
                            onZoomChange={setZoom}
                            onCropComplete={(_, pixels) => setArea(pixels)}
                            disableAutomaticStylesInjection
                        />
                    )}
                </div>
                <div className="flex items-center gap-3 text-muted-foreground">
                    <ZoomOut className="size-4 shrink-0" aria-hidden="true" />
                    <Slider
                        aria-label={t('Zoom')}
                        min={1}
                        max={4}
                        step={0.01}
                        value={[zoom]}
                        onValueChange={([value]) => setZoom(value)}
                    />
                    <ZoomIn className="size-4 shrink-0" aria-hidden="true" />
                </div>
                {failure && (
                    <p role="alert" className="text-sm text-destructive">
                        {failure}
                    </p>
                )}
                <DialogFooter>
                    <Button variant="outline" onClick={onClose} disabled={processing}>
                        {t('Cancel')}
                    </Button>
                    <Button onClick={apply} disabled={processing || !area}>
                        {t('Apply')}
                    </Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}

async function cropped(source: string, area: Area): Promise<Blob> {
    const image = new Image();
    image.src = source;
    await image.decode();

    const canvas = document.createElement('canvas');
    canvas.width = SIZE;
    canvas.height = SIZE;
    const context = canvas.getContext('2d');
    if (!context) {
        throw new Error('canvas');
    }
    context.drawImage(image, area.x, area.y, area.width, area.height, 0, 0, SIZE, SIZE);

    return new Promise((resolve, reject) =>
        canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error('canvas'))), 'image/png'),
    );
}
