// 本机图片的文字与二维码识别桥接，仅向调用方提供受限的识别结果。
// @author Andersen
#import <Foundation/Foundation.h>
#import <Vision/Vision.h>
#import <ImageIO/ImageIO.h>

/// 只处理输入字节，不访问路径或网络。返回写入的 UTF-8 字节数，失败时返回零。
size_t owl_vision(const uint8_t *bytes, size_t size, uint8_t *output, size_t capacity) {
    @autoreleasepool {
        @try {
            NSData *data = [NSData dataWithBytes:bytes length:size];
            CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
            if (!source) return 0;
            NSDictionary *metadata = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source, 0, NULL));
            CFRelease(source);
            double width = [metadata[(__bridge NSString *)kCGImagePropertyPixelWidth] doubleValue];
            double height = [metadata[(__bridge NSString *)kCGImagePropertyPixelHeight] doubleValue];
            if (width < 1 || height < 1 || width > 8192 || height > 8192 || width * height > 12000000) return 0;
            VNRecognizeTextRequest *ocr = [VNRecognizeTextRequest new];
            ocr.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
            ocr.recognitionLanguages = @[@"zh-Hans", @"en-US"];
            VNDetectBarcodesRequest *codes = [VNDetectBarcodesRequest new];
            codes.symbologies = @[VNBarcodeSymbologyQR];
            VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithData:data options:@{}];
            if (![handler performRequests:@[codes, ocr] error:nil]) return 0;
            NSMutableArray *qr = [NSMutableArray array], *text = [NSMutableArray array];
            for (VNBarcodeObservation *item in codes.results) {
                if (!item.payloadStringValue) return 0;
                [qr addObject:item.payloadStringValue];
            }
            for (VNRecognizedTextObservation *line in ocr.results) {
                NSString *value = [line topCandidates:1].firstObject.string;
                if (value) [text addObject:value];
            }
            NSData *json = [NSJSONSerialization dataWithJSONObject:@[qr, text] options:0 error:nil];
            if (json.length > capacity) return 0;
            [json getBytes:output length:json.length];
            return json.length;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}
