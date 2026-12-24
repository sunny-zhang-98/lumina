import { ref } from 'vue'
import { ElMessage } from 'element-plus'
import { uploadAsset } from '@/api/chat'

/** 待发送的图片（上传后拿到的资产句柄 + 本地预览 URL）。 */
export interface PendingImage {
  assetId: string
  mediaType: string
  width: number
  height: number
  previewUrl: string
}

/**
 * 待发图片的队列：上传、移除、粘贴 / 拖入 / 选文件三个入口。
 *
 * 图片先上传成资产（`uploadAsset`）再排队，发送时只带 assetId。
 * 预览 URL 是自己 `createObjectURL` 的，移除和清空时都要 revoke。
 */
export function usePendingImages() {
  const pendingImages = ref<PendingImage[]>([])
  const uploadingImages = ref(0)

  async function addImages(files: File[]): Promise<void> {
    const images = files.filter(f => f.type.startsWith('image/'))
    if (images.length === 0) return
    uploadingImages.value += images.length
    try {
      for (const f of images) {
        try {
          const asset = await uploadAsset(f)
          pendingImages.value.push({
            assetId: asset.asset_id,
            mediaType: asset.media_type,
            width: asset.width,
            height: asset.height,
            previewUrl: URL.createObjectURL(f),
          })
        } catch (e) {
          ElMessage.error(`图片上传失败：${e instanceof Error ? e.message : String(e)}`)
        } finally {
          uploadingImages.value -= 1
        }
      }
    } finally {
      if (uploadingImages.value < 0) uploadingImages.value = 0
    }
  }

  function removePendingImage(i: number): void {
    const item = pendingImages.value[i]
    if (item) URL.revokeObjectURL(item.previewUrl)
    pendingImages.value.splice(i, 1)
  }

  function onPaste(e: ClipboardEvent): void {
    const files = Array.from(e.clipboardData?.files ?? [])
    if (files.some(f => f.type.startsWith('image/'))) {
      e.preventDefault()
      void addImages(files)
    }
  }

  function onDrop(e: DragEvent): void {
    const files = Array.from(e.dataTransfer?.files ?? [])
    if (files.some(f => f.type.startsWith('image/'))) {
      e.preventDefault()
      void addImages(files)
    }
  }

  function onPickImages(e: Event): void {
    const input = e.target as HTMLInputElement
    void addImages(Array.from(input.files ?? []))
    input.value = ''
  }

  /** 发送后清空：连同预览 URL 一起回收。返回被清掉的那批（给 `send` 载荷用）。 */
  function clear(): PendingImage[] {
    const images = pendingImages.value
    pendingImages.value = []
    for (const p of images) URL.revokeObjectURL(p.previewUrl)
    return images
  }

  return {
    pendingImages,
    uploadingImages,
    addImages,
    removePendingImage,
    onPaste,
    onDrop,
    onPickImages,
    clear,
  }
}
